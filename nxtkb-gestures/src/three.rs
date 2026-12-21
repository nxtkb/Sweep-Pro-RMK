use super::{Action, Output, Point, Slots};

// All points use the same calibrated coordinates as the swipe classifier.
// Centroid deltas are sums over three fingers to avoid rounding each frame.
const HOLD_RADIUS: i64 = 100;
const SETTLE_MS: u64 = 120;
const STILL_BAND: i64 = 6;

#[derive(Default)]
pub(super) struct Triple {
    merge: Merge,
    // Diagnostic latches only. Neither participates in recognition.
    pub(super) short_rejoin: bool,
    pub(super) rebased: bool,
    origin: Option<[Point; 3]>,
    last: Slots,
    gap: Option<(u64, u8)>,
    landed: u64,
    peak: Point,
    swipe_started: bool,
    hold_blocked: bool,
    anchor: Point,
    last_travel: u64,
    last_motion: u64,
    delta: Point,
    reject: bool,
    pub(super) reject_reason: &'static str,
    pub(super) hold_reason: &'static str,
    incoherent: u32,
    coordinated: u32,
}
fn mask(s: &Slots) -> u8 {
    s.iter()
        .enumerate()
        .fold(0, |m, (i, p)| m | ((p.is_some() as u8) << i))
}
fn lengths([a, b, c]: [Point; 3]) -> [i64; 3] {
    [a.delta(b).sq(), b.delta(c).sq(), c.delta(a).sq()]
}

// The sensor may temporarily merge two contacts and swap their slot IDs
// on separation. Only preserve an already decisive vertical swipe. Match
// geometry one-to-one without using the two-contact coordinates for motion.
fn vertical_continuation(last: Slots, current: Slots, sign: i32) -> bool {
    let mut points = last.into_iter().flatten();
    let Some(a) = points.next() else { return false };
    let Some(b) = points.next() else { return false };
    let Some(c) = points.next() else { return false };
    let old = [a,b,c];
    let fits = |order:[usize;3]| {
        current.iter().flatten().zip(order).all(|(p,i)| {
            let d = p.delta(old[i]);
            d.0.abs() <= 200 && (24..=640).contains(&(sign*d.1))
        })
    };
    [[0,1,2],[0,2,1],[1,0,2],[1,2,0],[2,0,1],[2,1,0]].into_iter().any(fits)
}

impl Triple {
    pub(super) fn can_hold(&self) -> bool {
        self.origin.is_some() && !self.reject && !self.hold_blocked && self.gap.is_none()
    }

    pub(super) fn settled(&self, now: u64) -> bool {
        // Below the swipe threshold keep the original tolerance for noise.
        !self.swipe_started || now.saturating_sub(self.last_travel) >= SETTLE_MS
    }

    pub(super) fn timing(&self, now: u64) -> (u64, u64) {
        (now.saturating_sub(self.landed), now.saturating_sub(self.last_travel))
    }
    pub(super) fn finish(&self) -> Option<Output> {
        if self.reject && matches!(self.reject_reason, "gap_timeout" | "gap_jump" | "broken_contact") {
            return self.merge.direction.map(Output::Click);
        }
        if self.reject || !self.swipe_started {
            return None;
        }
        // Compare the strongest coordinated displacement on each axis at
        // lift. Give horizontal movement a smaller dead band than vertical.
        let Point(x, y) = self.peak;
        let action = if x.abs() * 100 >= y.abs() * 105 {
            if x < 0 {
                Action::SwipeLeft
            } else {
                Action::SwipeRight
            }
        } else if y.abs() * 100 >= x.abs() * 135 {
            if y < 0 { Action::Up } else { Action::Down }
        } else {
            // An ambiguous diagonal is neither a swipe nor a three-finger tap.
            return None;
        };
        Some(Output::Click(action))
    }
    pub(super) fn verdict(&self) -> &'static str {
        if self.reject && self.finish().is_some() { "merge_recovered" }
        else if self.reject { self.reject_reason }
        else if self.swipe_started {
            if self.finish().is_some() { "direction" } else { "diagonal" }
        } else if self.coordinated > 0 { "below_threshold" }
        else if self.incoherent > 0 { "incoherent" }
        else { "no_motion" }
    }
    pub(super) fn motion_counts(&self) -> (u32, u32) {
        (self.coordinated, self.incoherent)
    }
    pub(super) fn peaks(&self) -> Point {
        Point(self.peak.0 / 3, self.peak.1 / 3)
    }
    pub(super) fn track(
        &mut self,
        now: u64,
        slots: Slots,
        n: usize,
        threshold: i32,
        broad: u8,
    ) -> Option<Output> {
        self.merge.observe(now, slots, n, threshold, broad);
        if self.reject {
            return None;
        }
        let m = mask(&slots);
        let Point(x,y) = self.peaks();
        let vertical = self.swipe_started && self.coordinated >= 3
            && y.abs() >= 120 && y.abs() >= 2*x.abs();
        let near = slots.iter().zip(self.last).all(|(p, q)| match (*p, q) {
            (Some(a), Some(b)) => a.delta(b).sq() <= 128 * 128,
            (None, _) => true,
            _ => false,
        });
        if n < 3 {
            let (_, survivors) = *self.gap.get_or_insert((now, m));
            // Ordinary successive lifts may still commit the last candidate.
            if n != 2 || (!near && !vertical) || m != survivors {
                self.gap = Some((now, 0))
            }
            return None;
        }
        if vertical && mask(&self.last) == m && !near
            && self.gap.is_some_and(|(ms, s)| s != 0 && now - ms <= 60)
            && vertical_continuation(self.last, slots, y.signum()) {
            // Rebase after the merge. Do not count the slot jump as travel,
            // and keep the previous peak until clean lift.
            self.gap = None;
            self.last = slots;
            self.hold_blocked = true;
            self.rebased = true;
            self.hold_reason = "rejoined_swipe";
            self.origin = None;
        }
        if self.origin.is_some()
            && (mask(&self.last) != m
                || self
                    .gap
                    .is_some_and(|(ms, s)| s == 0 || now - ms > 80 || !near))
        {
            self.reject_reason = if mask(&self.last) != m { "slot_change" }
                else if self.gap.is_some_and(|(_, s)| s == 0) { "broken_contact" }
                else if self.gap.is_some_and(|(ms, _)| now - ms > 80) { "gap_timeout" }
                else { "gap_jump" };
            self.reject = true;
            return None;
        }
        // A rebase above already cleared gap. A normal lift never reaches here.
        self.short_rejoin |= self.gap.is_some();
        self.gap = None;
        let mut points = slots.iter().flatten().copied();
        let current = [points.next()?, points.next()?, points.next()?];
        let lens = lengths(current);
        let Some(start) = self.origin else {
            if lens.iter().any(|&v| v < 64 * 64) {
                self.reject_reason = "too_close";
                self.reject = true;
                return None;
            }
            self.origin = Some(current);
            self.landed = now;
            self.last_travel = now;
            self.last = slots;
            self.last_motion = now;
            return None;
        };
        let mut drift = Point::default();
        let mut energy = 0i64;
        let mut step = Point::default();
        for ((a, b), p) in current
            .into_iter()
            .zip(start)
            .zip(self.last.iter().flatten())
        {
            let d = a.delta(b);
            drift.0 += d.0;
            drift.1 += d.1;
            if !self.hold_blocked && d.sq() > HOLD_RADIUS * HOLD_RADIUS {
                self.hold_blocked = true;
                self.hold_reason = "finger_radius";
            }
            energy += d.sq();
            step.0 += a.0 - p.0;
            step.1 += a.1 - p.1;
        }
        self.last = slots;
        // Tolerate collective settling, but not a change of finger spacing
        // (pinch/spread). Compare each finger with the centroid displacement.
        if !self.hold_blocked {
            for (a, b) in current.into_iter().zip(start) {
                let d = a.delta(b);
                let relative = Point(3 * d.0 - drift.0, 3 * d.1 - drift.1);
                if !self.hold_blocked && relative.sq() > (3_i64 * 52).pow(2) {
                    self.hold_blocked = true;
                    self.hold_reason = "spacing";
                }
            }
        }
        // Integrate tiny steps against an anchor, not the previous scan:
        // a continuous slow swipe must not look like a stationary hold.
        if drift.delta(self.anchor).sq() >= (3 * STILL_BAND).pow(2) {
            self.anchor = drift;
            self.last_travel = now;
        }
        if step.travel() > 0 {
            if now - self.last_motion > 300 {
                self.delta = Point::default()
            }
            self.last_motion = now;
            self.delta.0 += step.0;
            self.delta.1 += step.1;
            // Keep signed peak excursions in summed coordinates. Equal
            // return travel must not reverse the first direction.
            if drift.sq() * 100 >= 75 * 3 * energy && energy > 0 {
                self.coordinated = self.coordinated.saturating_add(1);
                let Point(x, y) = self.delta;
                if x.abs() > self.peak.0.abs() {
                    self.peak.0 = x;
                }
                if y.abs() > self.peak.1.abs() {
                    self.peak.1 = y;
                }
                // On a settled contact, the R21 trace showed 22 units of
                // drift. Keep the configured threshold for fast flicks.
                let elapsed = now.saturating_sub(self.landed);
                let floor = if elapsed >= 70 { 28 } else { 0 };
                let distance = x.abs().max(y.abs());
                self.swipe_started |= distance >= 3 * threshold.max(floor);
                // A fast coordinated flick stays a swipe even if held at
                // its endpoint. A smaller candidate can still settle.
                if !self.hold_blocked && self.swipe_started
                    && elapsed <= 70
                    && distance >= 3 * 40
                    && distance as u64 >= 3 * elapsed {
                    self.hold_blocked = true;
                    self.hold_reason = "fast_flick";
                }
            } else {
                self.incoherent = self.incoherent.saturating_add(1);
            }
        }
        None
    }
}

// Secondary evidence for vertical swipes only. Track the isolated outer
// finger through a merge. Never interpret the merged contact as movement.
// Confirm using three separated points again, ordered by x rather than ID.
#[derive(Default)]
struct Merge {
    start: Option<[Point;3]>,
    last: [Point;3],
    since: u64,
    scans: u8,
    gap: Option<u64>,
    anchor: Option<(usize,Point)>,
    rejoined: bool,
    invalid: bool,
    direction: Option<Action>,
}
impl Merge {
    fn cancel(&mut self) {
        self.invalid=true;
        self.direction=None;
    }
    fn observe(&mut self, now:u64, slots:Slots, n:usize, threshold:i32, broad:u8) {
        if self.invalid {return}
        if n<2 {
            // Ordinary successive lift is allowed; a new touch cannot rearm.
            self.invalid=true;
            return;
        }
        if self.start.is_some() && now-self.since>1000 {
            self.cancel();
            return;
        }
        if n==2 {
            if self.scans<3 {self.cancel();return}
            let t=*self.gap.get_or_insert(now);
            if now-t>350 {self.cancel();return}
            if let Some((side,prev))=self.anchor {
                let Some(p)=slots.iter().flatten().min_by_key(|p|p.delta(prev).sq()) else {return};
                if p.delta(prev).sq()>240*240 {self.cancel();return}
                self.anchor=Some((side,*p));
            } else {
                for (i,p) in slots.iter().enumerate() {
                    let Some(p)=p else {continue};
                    if broad & (1<<i)==0 {continue}
                    let other=slots.iter().enumerate().find_map(|(j,q)| if j!=i {*q} else {None});
                    let Some(q)=other else {continue};
                    let side=if p.0<q.0 {2} else {0};
                    let a=self.last[2-side];
                    let b=self.last[1];
                    if (b.0-a.0).abs()<=560 && p.0>=a.0.min(b.0)-80 && p.0<=a.0.max(b.0)+80
                        && (p.0-q.0).abs()>=400 && q.delta(self.last[side]).sq()<=300*300 {
                        self.anchor=Some((side,q));
                        break;
                    }
                }
            }
            return;
        }
        let mut iter=slots.into_iter().flatten();
        let (Some(a),Some(b),Some(c))=(iter.next(),iter.next(),iter.next()) else {return};
        let mut points=[a,b,c];
        points.sort_unstable_by_key(|p|p.0);
        if self.start.is_none() {
            self.since=now;
            self.start=Some(points);
        }
        self.scans=self.scans.saturating_add(1);
        self.last=points;
        if let Some(t)=self.gap.take() {
            if now-t>350 {self.cancel();return}
            if let Some((side,p))=self.anchor.take() {
                if points[side].delta(p).sq()>320*320 {self.cancel();return}
                self.rejoined=true;
            }
        }
        if !self.rejoined {return}
        let Some(start)=self.start else {return};
        let required=(threshold*3).max(360);
        let sign=(points[1].1-start[1].1).signum();
        let mut low=i32::MAX;
        let mut high=0;
        for (a,b) in points.into_iter().zip(start) {
            let Point(x,y)=a.delta(b);
            let forward=y*sign;
            if forward<required || forward<2*x.abs() || x.abs()>480 {return}
            low=low.min(forward);
            high=high.max(forward);
        }
        if high-low>high/3 {return}
        let action=if sign>0 {Action::Down} else {Action::Up};
        if self.direction.is_some_and(|d| d!=action) {self.cancel();return}
        self.direction=Some(action);
    }
}
