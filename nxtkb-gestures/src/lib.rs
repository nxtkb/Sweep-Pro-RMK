#![no_std]
//! One decision per IQS5xx scan. Logical coordinates match the rotated TPS65.
//! No scheduler, allocation or transport dependencies. The Mac preview/replay
//! can consume exactly the same packets as the right half.
pub mod iqs;
mod three;
use three::Triple;

pub const WIDTH: i32 = 2048;
pub const HEIGHT: i32 = 3072;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Point(pub i32, pub i32);
impl Point {
    fn delta(self, prev: Self) -> Self {
        Self(self.0 - prev.0, self.1 - prev.1)
    }
    fn travel(self) -> i32 {
        self.0.abs() + self.1.abs()
    }
    fn sq(self) -> i64 {
        i64::from(self.0).pow(2) + i64::from(self.1).pow(2)
    }
}
pub type Slots = [Option<Point>; 5];
#[derive(Clone, Copy, Debug, Default)]
pub struct Frame {
    pub slots: Slots,
    pub relative: Point,
    pub tap: bool,
    pub two_tap: bool,
    pub hold: bool,
    pub scroll: bool,
    pub invalid: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Left,
    Right,
    Lookup,
    Up,
    Down,
    SwipeLeft,
    SwipeRight,
    Close,
    Edge,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    Move(i16, i16),
    Scroll(i16, i16),
    Click(Action),
    // Includes the first displacement so the activation scan is not lost.
    DragStart(i16, i16),
    Release,
    Open,
    Shortcut(u8),
}
/// Observe two-contact frames here for future companion features. No BLE
/// bridge or alternate zoom key bindings are enabled in the split build.
pub trait Extension {
    fn observe(&mut self, now: u64, frame: &Frame, decision: Option<Output>);
}
impl Extension for () {
    fn observe(&mut self, _: u64, _: &Frame, _: Option<Output>) {}
}

#[derive(Default)]
enum Edge {
    #[default]
    Idle,
    Watch(u64, [Point; 2]),
    Armed,
    Bypass,
}
impl Edge {
    fn consume(&mut self, now: u64, [a, b]: [Point; 2], width: i32) -> bool {
        match *self {
            Edge::Idle
                if a.0.min(b.0) <= WIDTH * width / 100
                    && (a.0 + b.0) / 2 <= WIDTH * (width + 8) / 100 =>
            {
                *self = Self::Watch(now, [a, b]);
                true
            }
            Edge::Armed => true,
            Edge::Watch(time, [p, q]) => {
                // After rotation, inward travel from the left is positive X.
                let u = a.delta(p);
                let v = b.delta(q);
                let x = (u.0 + v.0) / 2;
                let y = ((u.1 + v.1) / 2).abs();
                let slop = WIDTH / 32;
                if now - time > 450 || x < -slop || (y > slop && y > x) {
                    *self = Self::Bypass;
                    false
                } else {
                    if x >= WIDTH / 8 && 2 * y <= x && u.0.min(v.0) >= slop {
                        *self = Self::Armed;
                    }
                    true
                }
            }
            _ => {
                *self = Self::Bypass;
                false
            }
        }
    }
}

#[derive(Default)]
pub struct Gestures {
    started: u64,
    peak: usize,
    blocked: bool,
    recover: bool,
    clean: u8,
    motion_only: bool,
    last: Slots,
    arm: Option<(u64, Point)>,
    drag_origin: Option<Point>,
    dragging: bool,
    edge: Edge,
    scrolling: bool,
    axis: Option<bool>,
    locked: bool,
    separation: Option<i32>,
    zoomed: bool,
    scroll_rest: Point,
    cursor_rest: Point,
    triple: Triple,
    travel: i32,
}

fn divided(rest: &mut Point, d: Point, div: i32, make: fn(i16, i16) -> Output) -> Option<Output> {
    let x = rest.0 + d.0;
    let y = rest.1 + d.1;
    *rest = Point(x % div, y % div);
    (x / div != 0 || y / div != 0).then(|| make((x / div) as i16, (y / div) as i16))
}

impl Gestures {
    // Previously established one-finger motion can resume sooner.
    // Other cancellations require a longer sequence of clean moving samples.
    fn glitch(&mut self) -> Option<Output> {
        let recover = self.recover || (self.peak == 1 && !self.dragging && !self.locked);
        let out = self.cancel();
        self.recover = recover;
        out
    }
    pub fn suppressed(&self) -> bool {
        self.blocked
    }
    /// Never emit a click after a cancellation until a clean lift.
    pub fn cancel(&mut self) -> Option<Output> {
        let release = self.dragging;
        *self = Self {
            blocked: true,
            ..Self::default()
        };
        release.then_some(Output::Release)
    }

    pub fn process(
        &mut self,
        now: u64,
        frame: Frame,
        companion: &mut impl Extension,
    ) -> Option<Output> {
        let decision = self.update(now, frame);
        companion.observe(now, &frame, decision);
        decision
    }

    pub fn update(&mut self, now: u64, f: Frame) -> Option<Output> {
        self.tuned(
            now,
            f,
            &[117, 0, 50, 50, 50, 50, 2, 0, 40, 220, 0, 12, 60, 0, 50, 1],
        )
    }
    pub fn tuned(&mut self, now: u64, mut f: Frame, c: &[u8; 16]) -> Option<Output> {
        let flags = c[0];
        let time = u16::from_le_bytes([c[9], c[10]]) as u64;
        let limit = 4 + c[5] as i32 * 2 / 5;
        let drag = flags & 4 != 0;
        let lock = drag && flags & 8 != 0;
        if flags & 1 == 0 || (self.locked && !lock) || (self.dragging && !drag) {
            return self.cancel();
        }
        if f.invalid {
            return if f.slots.iter().flatten().count() <= 1 {
                self.glitch()
            } else {
                self.cancel()
            };
        }
        for _ in 0..c[7] {
            f.relative = Point(-f.relative.1, f.relative.0);
            for p in f.slots.iter_mut().flatten() {
                *p = Point(WIDTH - p.1 * WIDTH / HEIGHT, p.0 * HEIGHT / WIDTH)
            }
        }
        let mut points = f.slots.iter().flatten().copied();
        let n = points.clone().count();
        if self.blocked {
            if n == 0 {
                *self = Self::default()
            } else if n > 1 {
                self.recover = false;
                self.clean = 0;
                self.last = Slots::default();
            } else {
                let stable =
                    self.last.iter().zip(f.slots).any(
                        |(p, q)| matches!((p,q),(Some(a),Some(b)) if a.delta(b).travel()<=240),
                    );
                self.clean = if !self.recover && f.relative.travel() == 0 {
                    0
                } else if stable {
                    self.clean + 1
                } else {
                    1
                };
                self.last = f.slots;
                if self.clean >= if self.recover { 3 } else { 9 } {
                    *self = Self {
                        motion_only: true,
                        peak: 1,
                        last: f.slots,
                        started: now,
                        ..Self::default()
                    };
                }
            }
            return None;
        }
        if n == 0 {
            if self.peak == 0 {
                return None;
            }
            let last = self.last.iter().flatten().next().copied();
            let tap = !self.motion_only && now - self.started <= time && self.travel <= limit;
            if self.dragging && lock && !(self.locked && tap) {
                *self = Self {
                    locked: true,
                    dragging: true,
                    ..Self::default()
                };
                return None;
            }
            let result = if self.dragging {
                Some(Output::Release)
            } else if self.peak == 3 {
                self.triple.finish(tap)
            } else if matches!(self.edge, Edge::Armed) {
                Some(Output::Click(Action::Edge))
            } else if self.scrolling || self.zoomed {
                None
            } else if self.peak == 2 && tap && (f.two_tap || time > 250 || c[5] > 50) {
                Some(Output::Click(Action::Right))
            } else if self.peak == 1 && tap && (f.tap || time > 250 || c[5] > 50) {
                Some(Output::Click(Action::Left))
            } else {
                None
            };
            *self = Self::default();
            if result == Some(Output::Click(Action::Left)) {
                self.arm = last.map(|p| (now, p))
            }
            return result;
        }
        if (self.motion_only && n > 1)
            || n > 3
            || (self.dragging && n > 1)
            || ((self.scrolling || matches!(self.edge, Edge::Armed)) && n > 2)
        {
            return self.cancel();
        }
        let first = self.peak == 0;
        if first {
            self.started = now
        }
        self.peak = self.peak.max(n);
        let last = core::mem::replace(&mut self.last, f.slots);
        if !first {
            let mut max_travel = 0;
            for (a, b) in last.into_iter().zip(f.slots) {
                if let (Some(a), Some(b)) = (a, b) {
                    max_travel = max_travel.max(a.delta(b).travel());
                }
            }
            self.travel = self.travel.saturating_add(max_travel);
        }
        if self.peak == 3 {
            return self.triple.track(now, f.slots, n, c[8] as i32);
        }
        let a = points.next()?;
        if n == 2 {
            // Do not compare points from two different pairs (lift and re-touch).
            if last.iter().flatten().count() == 2
                && last
                    .iter()
                    .zip(f.slots)
                    .any(|(p, q)| p.is_some() != q.is_some())
            {
                return self.cancel();
            }
            self.drag_origin = None;
            let b = points.next()?;
            if self.edge.consume(now, [a, b], c[11] as i32) {
                return None;
            }
            if c[1] & 2 != 0 && !self.scrolling {
                let span = a.delta(b).travel();
                let delta = span - *self.separation.get_or_insert(span);
                if delta.abs() >= 160 {
                    self.zoomed = true;
                    self.separation = Some(span);
                    return Some(Output::Shortcut(if delta > 0 { 11 } else { 12 }));
                }
                if self.zoomed || delta.abs() > 45 {
                    return None;
                }
            }
            if !f.scroll || flags & 32 == 0 {
                self.scroll_rest = Point::default();
                return None;
            }
            self.scrolling = true;
            // H is positive to the right. RMK negates V once on the left.
            let Point(mut x, mut y) = f.relative;
            if flags & 128 != 0 && (x != 0 || y != 0) {
                if *self.axis.get_or_insert(y.abs() >= x.abs()) {
                    x = 0
                } else {
                    y = 0
                }
            }
            let sign = if flags & 64 != 0 { 1 } else { -1 };
            return divided(
                &mut self.scroll_rest,
                Point(x * sign * c[4] as i32, y * sign * c[3] as i32),
                1600,
                Output::Scroll,
            );
        }
        if self.peak == 2 {
            if !matches!(self.edge, Edge::Armed) {
                self.edge = Edge::Bypass
            }
            self.scroll_rest = Point::default();
            return None;
        }
        if first
            && drag
            && let Some((ms, p)) = self.arm.take()
            && now - ms <= 240
            && a.delta(p).travel() <= 240
        {
            self.drag_origin = Some(a)
        }
        let slot = f.slots.iter().position(Option::is_some)?;
        if !first && last[slot].is_none() {
            return self.glitch();
        }
        // At 50% and no acceleration one sensor count is one HID count.
        let gain = 2
            * c[2] as i32
            * (if flags & 2 != 0 {
                100 + f.relative.travel().min(100)
            } else {
                100
            });
        if self.dragging {
            let d = f.relative;
            return divided(
                &mut self.cursor_rest,
                Point(d.0 * gain, d.1 * gain),
                10000,
                Output::Move,
            );
        }
        if drag && f.hold && !self.motion_only {
            self.dragging = true;
            return Some(Output::DragStart(0, 0));
        }
        if let Some(p) = self.drag_origin {
            let d = a.delta(p);
            if d.travel() < 16 {
                return None;
            }
            self.dragging = true;
            // Do not replay the whole drag recognition distance.
            let step = f.relative;
            return Some(
                divided(
                    &mut self.cursor_rest,
                    Point(step.0 * gain, step.1 * gain),
                    10000,
                    Output::DragStart,
                )
                .unwrap_or(Output::DragStart(0, 0)),
            );
        }
        if first {
            return None;
        }
        divided(
            &mut self.cursor_rest,
            Point(f.relative.0 * gain, f.relative.1 * gain),
            10000,
            Output::Move,
        )
    }
}

#[cfg(test)]
mod tests;
