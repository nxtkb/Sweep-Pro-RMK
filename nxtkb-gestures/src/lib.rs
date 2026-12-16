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
    fn consume(&mut self, now: u64, [a, b]: [Point; 2]) -> bool {
        match *self {
            Edge::Idle
                if a.0.max(b.0) >= WIDTH - WIDTH / 8 && (a.0 + b.0) / 2 >= WIDTH - WIDTH / 5 =>
            {
                *self = Self::Watch(now, [a, b]);
                true
            }
            Edge::Armed => true,
            Edge::Watch(time, [p, q]) => {
                let u = p.delta(a);
                let v = q.delta(b);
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
    last: Slots,
    arm: Option<(u64, Point)>,
    drag_origin: Option<Point>,
    dragging: bool,
    edge: Edge,
    scrolling: bool,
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
    /// Reset, bus failure or palm. Quarantine until a clean lift, never click.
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
        if f.invalid {
            return self.cancel();
        }
        let mut points = f.slots.iter().flatten().copied();
        let n = points.clone().count();
        if self.blocked {
            if n == 0 {
                *self = Self::default()
            }
            return None;
        }
        if n == 0 {
            if self.peak == 0 {
                return None;
            }
            let last = self.last.iter().flatten().next().copied();
            let result = if self.dragging {
                Some(Output::Release)
            } else if self.peak == 3 {
                self.triple
                    .finish(now - self.started <= 220 && self.travel <= 24)
            } else if matches!(self.edge, Edge::Armed) {
                Some(Output::Click(Action::Edge))
            } else if self.scrolling {
                None
            } else if self.peak == 2 && f.two_tap {
                Some(Output::Click(Action::Right))
            } else if self.peak == 1 && f.tap {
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
        if n > 3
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
            return self.triple.track(now, f.slots, n);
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
            if self.edge.consume(now, [a, points.next()?]) {
                return None;
            }
            if !f.scroll {
                self.scroll_rest = Point::default();
                return None;
            }
            self.scrolling = true;
            // H is positive to the right. RMK negates V once on the left.
            return divided(&mut self.scroll_rest, f.relative, 32, Output::Scroll);
        }
        if self.peak == 2 {
            if !matches!(self.edge, Edge::Armed) {
                self.edge = Edge::Bypass
            }
            self.scroll_rest = Point::default();
            return None;
        }
        if first
            && let Some((ms, p)) = self.arm.take()
            && now - ms <= 240
            && a.delta(p).travel() <= 240
        {
            self.drag_origin = Some(a)
        }
        let slot = f.slots.iter().position(Option::is_some)?;
        if !first && last[slot].is_none() {
            return self.cancel();
        }
        if self.dragging {
            let d = a.delta(last[slot]?);
            return (d.travel() != 0).then_some(Output::Move(d.0 as i16, d.1 as i16));
        }
        if f.hold {
            self.dragging = true;
            return Some(Output::DragStart(0, 0));
        }
        if let Some(p) = self.drag_origin {
            let d = a.delta(p);
            if d.travel() < 32 {
                return None;
            }
            self.dragging = true;
            return Some(Output::DragStart(d.0 as i16, d.1 as i16));
        }
        if first {
            return None;
        }
        divided(&mut self.cursor_rest, f.relative, 2, Output::Move)
    }
}

#[cfg(test)]
mod tests;
