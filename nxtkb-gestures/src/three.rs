use super::{Action, Output, Point, Slots};

#[derive(Default)]
pub(super) struct Triple {
    origin: Option<[Point; 3]>,
    last: Slots,
    gap: Option<(u64, u8)>,
    candidate: Option<Output>,
    recognized: Option<Output>,
    swipe: Option<Action>,
    last_motion: u64,
    delta: Point,
    reject: bool,
}
fn mask(s: &Slots) -> u8 {
    s.iter()
        .enumerate()
        .fold(0, |m, (i, p)| m | ((p.is_some() as u8) << i))
}
fn lengths([a, b, c]: [Point; 3]) -> [i64; 3] {
    [a.delta(b).sq(), b.delta(c).sq(), c.delta(a).sq()]
}

impl Triple {
    pub(super) fn finish(&self, tap: bool) -> Option<Output> {
        if self.reject {
            return None;
        }
        self.recognized
            .or(self.swipe.map(Output::Click))
            .or(tap.then_some(Output::Click(Action::Lookup)))
    }
    pub(super) fn track(
        &mut self,
        now: u64,
        slots: Slots,
        n: usize,
        threshold: i32,
    ) -> Option<Output> {
        if self.reject || self.recognized.is_some() {
            return None;
        }
        let m = mask(&slots);
        let near = slots.iter().zip(self.last).all(|(p, q)| match (*p, q) {
            (Some(a), Some(b)) => a.delta(b).sq() <= 128 * 128,
            (None, _) => true,
            _ => false,
        });
        if n < 3 {
            self.candidate = None;
            let (_, survivors) = *self.gap.get_or_insert((now, m));
            // Ordinary successive lifts may still commit the last candidate.
            if n != 2 || !near || m != survivors {
                self.gap = Some((now, 0))
            }
            return None;
        }
        if self.origin.is_some()
            && (mask(&self.last) != m
                || self
                    .gap
                    .is_some_and(|(ms, s)| s == 0 || now - ms > 80 || !near))
        {
            self.reject = true;
            return None;
        }
        self.gap = None;
        let mut points = slots.iter().flatten().copied();
        let current = [points.next()?, points.next()?, points.next()?];
        let lens = lengths(current);
        let Some(start) = self.origin else {
            if lens.iter().any(|&v| v < 64 * 64) {
                self.reject = true;
                return None;
            }
            self.origin = Some(current);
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
            energy += d.sq();
            step.0 += a.0 - p.0;
            step.1 += a.1 - p.1;
        }
        self.last = slots;
        // Three pairwise distances plus a translation veto prevent uneven
        // parallel swipes from becoming Launchpad. Require two matching scans.
        let base = lengths(start);
        let total = lens.iter().sum::<i64>() * 100;
        let original = base.iter().sum::<i64>();
        let pairs = lens.into_iter().zip(base);
        let kind = if drift.sq() * 100 >= 75 * 3 * energy {
            None
        } else if total <= 64 * original
            && pairs.clone().filter(|(a, b)| a * 100 <= b * 81).count() >= 2
        {
            Some(Output::Click(Action::Close))
        } else if total >= 144 * original && pairs.filter(|(a, b)| a * 100 >= b * 121).count() >= 2
        {
            Some(Output::Open)
        } else {
            None
        };
        if kind.is_some() && kind == self.candidate {
            self.recognized = kind;
            return None;
        }
        self.candidate = kind;
        if step.travel() > 0 && self.swipe.is_none() {
            if now - self.last_motion > 300 {
                self.delta = Point::default()
            }
            self.last_motion = now;
            self.delta.0 += step.0;
            self.delta.1 += step.1;
            let Point(x, y) = self.delta;
            // Accumulate the sum, avoiding loss on slow centroid motion.
            if x.abs().max(y.abs()) >= 3 * threshold && drift.sq() * 100 >= 75 * 3 * energy {
                self.swipe = if y.abs() > x.abs() {
                    Some(if y < 0 { Action::Up } else { Action::Down })
                } else if x.abs() > y.abs() {
                    Some(if x < 0 {
                        Action::SwipeLeft
                    } else {
                        Action::SwipeRight
                    })
                } else {
                    None
                };
            }
        }
        None
    }
}
