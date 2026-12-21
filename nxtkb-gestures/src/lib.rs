#![no_std]
//! One decision per IQS5xx scan. Logical coordinates match the rotated TPS65.
//! No scheduler, allocation or transport dependencies. The Mac preview/replay
//! can consume exactly the same packets as the right half.
pub mod iqs;
mod three;
mod drag3;
mod vertical;
mod horizontal;
pub use vertical::{Coast, Glide};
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
    pub broad: u8, // slots covering several channels with a substantial signal
    pub relative: Point,
    pub tap: bool,
    pub two_tap: bool,
    pub hold: bool,
    pub scroll: bool,
    pub invalid: bool,
    pub strength: u16,
    pub area: u8,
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
    ThreeHold,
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
#[derive(Clone, Copy, Debug, Default)]
pub struct EdgeTrace {
    pub start_x: [i32; 2],
    pub dx: [i32; 2],
    pub dy: i32,
    pub ms: u64,
    pub early: &'static str,
    pub verdict: &'static str,
}
impl Edge {
    fn consume(&mut self, now: u64, [a, b]: [Point; 2], width: i32, trace: &mut EdgeTrace) -> bool {
        match *self {
            Edge::Idle => {
                trace.start_x = [a.0, b.0];
                // Only the outer finger needs to touch the left strip. A second
                // finger naturally rests well inside the pad. Both must travel.
                if width == 0 || a.0.min(b.0) > WIDTH * width / 150 {
                    trace.verdict = "outside";
                    *self = Self::Bypass;
                    return false;
                }
                if a.0.max(b.0) > WIDTH * 3 / 5 {
                    trace.verdict = "span";
                    *self = Self::Bypass;
                    return false;
                }
                trace.verdict = "short";
                *self = Self::Watch(now, [a, b]);
                true
            }
            Edge::Armed => true,
            Edge::Watch(time, [p, q]) => {
                let u = a.delta(p);
                let v = b.delta(q);
                let x = (u.0 + v.0) / 2;
                let y = u.1.abs().max(v.1.abs());
                let min_x = u.0.min(v.0);
                let elapsed = now - time;
                trace.dx = [u.0, v.0];
                trace.dy = y;
                trace.ms = elapsed;
                // Use net travel from touchdown. The leading finger can move
                // well before the other leaves the physical rim.
                const SETTLE_MS: u64 = 150;
                const DEADLINE_MS: u64 = 550;
                let common_y = (u.1 + v.1).abs() / 2;
                let uneven = x >= 112 && min_x < x / 3;
                let vertical = common_y > 56 && 3 * common_y > 2 * x;
                let strong_vertical = common_y >= 128
                    && common_y > 2 * x.abs()
                    && u.1.signum() == v.1.signum()
                    && u.1.abs().min(v.1.abs()) >= 64;
                // Yield to opposed movement before zoom loses its first scans.
                let opposed = (min_x <= -20 && u.0.max(v.0) >= 20)
                    || (u.1.signum() != v.1.signum()
                        && u.1.abs().min(v.1.abs()) >= 24
                        && y > 2 * x.abs());
                let reject = if elapsed > DEADLINE_MS {
                    "timeout"
                } else if opposed {
                    "opposed"
                } else if min_x < -32 {
                    "reverse"
                } else if strong_vertical || (elapsed >= SETTLE_MS && vertical) {
                    "vertical"
                } else if elapsed >= SETTLE_MS && uneven {
                    "uneven"
                } else {
                    if x >= WIDTH * 5 / 32
                        && min_x >= WIDTH / 10
                        && !uneven
                        && 2 * common_y <= x
                        && 3 * y <= 2 * x
                    {
                        trace.verdict = "armed";
                        *self = Self::Armed;
                    } else if elapsed < SETTLE_MS && trace.early.is_empty() {
                        // Record the first transient that R19 would have rejected.
                        if y > 56 && 3 * y > 2 * x {
                            trace.early = "vertical";
                        } else if uneven {
                            trace.early = "uneven";
                        } else if elapsed >= 100 && x < elapsed as i32 {
                            trace.early = "slow";
                        }
                    }
                    return true;
                };
                trace.verdict = reject;
                *self = Self::Bypass;
                false
            }
            Edge::Bypass => false,
        }
    }
}

// Keep the single-finger tap classifier independent of cursor and multi-touch gain.
#[derive(Default, Clone, Copy, Debug)]
pub struct TapTrace {
    origin: Point,
    pub radius_sq: i64,
    pub samples: u32,
    pub strength: u16,
    pub area: u8,
    pub chip: bool,
    pub motion: bool,
    hold: bool,
}
impl TapTrace {
    fn observe(&mut self, p: Point, f: &Frame) {
        if self.samples == 0 {
            self.origin = p;
        }
        self.samples = self.samples.saturating_add(1);
        self.radius_sq = self.radius_sq.max(p.delta(self.origin).sq());
        self.strength = self.strength.max(f.strength);
        self.area = self.area.max(f.area);
        self.chip |= f.tap;
        self.hold |= f.hold;
        self.motion |= f.relative != Point::default();
    }
}
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum TapReason {
    Chip,
    Assist,
    TooShort,
    Timeout,
    Offset,
    Motion,
    Drag,
    Recovery,
    Hold,
    Invalid,
    Disabled,
}
#[derive(Debug, Copy, Clone)]
pub struct TapReport {
    pub trace: TapTrace,
    pub duration: u64,
    pub radius: i32,
    pub reason: TapReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairReason {
    Invalid,
    Zoom,
    Scroll,
    Edge,
    Timeout,
    Motion,
    Chip,
    Assist,
    Unconfirmed,
}
#[derive(Debug, Clone, Copy)]
pub struct PairReport {
    pub duration: u64,
    pub radius_sq: i64,
    pub radius: i32,
    pub chip: bool,
    pub reason: PairReason,
    pub excursions: u8,
    pub pair_frames: u16,
    pub extra_frames: u16,
    pub relative: bool,
}
// Track each contact relative to its own landing point. Repeated small
// fluctuations must not accumulate as travel, including on staggered lifts.
#[derive(Default)]
struct PairTap {
    origins: Slots,
    excursions: u8,
    pair_frames: u16,
    extra_frames: u16,
    third: Option<(u64, Slots)>,
    relative: bool,
    moving_slots: u8,
    radius_sq: i64,
    chip: bool,
    interrupted: bool,
}
impl PairTap {
    fn observe(&mut self, frame: &Frame, n: usize, peak: usize, last: &Slots) {
        self.chip |= frame.two_tap;
        self.relative |= frame.relative != Point::default();
        if n == 2 {
            self.pair_frames = self.pair_frames.saturating_add(1);
        }
        if peak == 2 && n == 2 && last.iter().flatten().count() != 2 {
            self.interrupted = true;
        }
        for (i, (origin, sample)) in self.origins.iter_mut().zip(frame.slots).enumerate() {
            if let Some(p) = sample {
                let start = *origin.get_or_insert(p);
                let r2 = p.delta(start).sq();
                self.radius_sq = self.radius_sq.max(r2);
                if r2 > 32 * 32 {
                    self.moving_slots |= 1 << i;
                }
                if r2 > 52 * 52 {
                    self.excursions = self.excursions.saturating_add(1);
                }
            }
        }
        self.interrupted |= self.origins.iter().flatten().count() > 2;
    }
}
const HOLD_MS: u64 = 450;
const PAIR_HOLD_DRIFT: i64 = 90;
#[derive(Default)]
enum Hold {
    #[default]
    Idle,
    Tracking {
        since: u64,
        slots: Slots,
        count: usize,
    },
    Cancelled,
    Fired,
}

#[derive(Default)]
pub struct Gestures {
    drag_mode: bool,
    drag3: drag3::Drag3,
    hold: Hold,
    stop_reason: &'static str,
    hold_reason: &'static str,
    pair_tap: PairTap,
    single: TapTrace,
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
    edge_trace: EdgeTrace,
    scrolling: bool,
    scroll_emitted: bool,
    scroll_motion: bool,
    axis: Option<bool>,
    axis_pending: Point,
    scroll_start: Point,
    locked: bool,
    pair_origin: Option<[Point; 2]>,
    spread_steps: u8,
    pinch_delta: i32,
    pinch_scans: u8,
    zoomed: bool,
    pan_rest: i32,
    horizontal: horizontal::Horizontal,
    vertical: vertical::Vertical,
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
    // Evaluate on lift, before the gesture state is cleared. XY jitter does not
    // accumulate. The same geometric threshold applies on either side of 50.
    pub fn tap_report(&self, now: u64, f: &Frame, c: &[u8; 16]) -> Option<TapReport> {
        if self.peak != 1 || f.slots.iter().any(Option::is_some) {
            return None;
        }
        let duration = now.saturating_sub(self.started);
        let time = u16::from_le_bytes([c[9], c[10]]) as u64;
        let mut trace = self.single;
        trace.chip |= f.tap;
        // Preserve the R10 curve through 50. Above 50, accept more absolute
        // jitter only for stationary contacts. Bound even native taps.
        let sens = i32::from(c[5].min(100));
        let radius = if sens <= 50 {
            12 + sens * 2 / 5
        } else {
            let extra = if trace.chip { 64 } else { 48 };
            32 + (sens - 50) * extra / 50
        };
        let reason = if f.invalid {
            TapReason::Invalid
        } else if c[0] & 1 == 0 {
            TapReason::Disabled
        } else if self.dragging {
            TapReason::Drag
        } else if self.motion_only || trace.samples == 0 {
            TapReason::Recovery
        } else if trace.hold || f.hold {
            TapReason::Hold
        } else if duration > time {
            TapReason::Timeout
        } else if trace.motion {
            TapReason::Motion
        } else if trace.radius_sq > i64::from(radius).pow(2) {
            TapReason::Offset
        } else if trace.chip {
            TapReason::Chip
        } else if duration < 25 {
            TapReason::TooShort
        } else {
            TapReason::Assist
        };
        Some(TapReport {
            trace,
            duration,
            radius,
            reason,
        })
    }

    // Previously established one-finger motion can resume sooner.
    // Other cancellations require a longer sequence of clean moving samples.
    fn glitch(&mut self, reason: &'static str) -> Option<Output> {
        let recover = self.recover || (self.peak == 1 && !self.dragging && !self.locked);
        let out = self.stop_with(reason);
        self.recover = recover;
        out
    }
    pub fn suppressed(&self) -> bool {
        self.blocked
    }
    /// Never emit a click after a cancellation until a clean lift.
    pub fn cancel(&mut self) -> Option<Output> {
        self.stop_with("external")
    }

    fn stop_with(&mut self, reason: &'static str) -> Option<Output> {
        let release = self.dragging;
        *self = Self {
            blocked: true,
            stop_reason: reason,
            ..Self::default()
        };
        release.then_some(Output::Release)
    }

    /// Accepted 80 ms rejoins and 60 ms vertical rebases in the current contact.
    pub fn rejoin_flags(&self) -> (bool, bool) {
        (self.triple.short_rejoin, self.triple.rebased)
    }

    pub fn diagnostic(&self) -> (&'static str, &'static str, &'static str, u32, u32) {
        let hold = match self.hold {
            Hold::Cancelled => self.hold_reason,
            Hold::Tracking { .. } => "tracking",
            Hold::Fired => "fired",
            Hold::Idle => "idle",
        };
        let (ok, rejected) = self.triple.motion_counts();
        let swipe = if self.peak == 3 { self.triple.verdict() } else { "none" };
        (self.stop_reason, hold, swipe, ok, rejected)
    }
    fn cancel_hold(&mut self, reason: &'static str) {
        if !matches!(self.hold, Hold::Cancelled) {
            self.hold_reason = reason;
        }
        self.hold = Hold::Cancelled;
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

    pub fn vertical_rate(&self) -> i32 {
        self.vertical.rate
    }

    pub fn horizontal_from_positions(&self) -> bool {
        self.horizontal.active
    }

    pub fn vertical_from_positions(&self) -> bool {
        self.vertical.using_positions
    }

    pub fn edge_trace(&self) -> Option<EdgeTrace> {
        (self.peak == 2 && !self.edge_trace.verdict.is_empty()).then_some(self.edge_trace)
    }

    pub fn pair_status(&self) -> Option<(&'static str, Option<u64>)> {
        if self.peak != 2 {
            return None;
        }
        let mode = if self.scroll_emitted {
            "wheel"
        } else if self.zoomed {
            "zoom"
        } else if matches!(self.edge, Edge::Armed) {
            "edge"
        } else if self.scrolling {
            "intent"
        } else {
            "pair"
        };
        Some((
            mode,
            self.pair_tap
                .third
                .as_ref()
                .map(|(t, _)| t.saturating_sub(self.started)),
        ))
    }

    pub fn triple_peaks(&self) -> Option<Point> {
        (self.peak == 3).then(|| self.triple.peaks())
    }

    pub fn triple_report(&self, now: u64) -> Option<(Point, u64, u64, &'static str)> {
        let peak = self.triple_peaks()?;
        let (duration, quiet) = self.triple.timing(now);
        let state = match self.hold {
            Hold::Fired => "fired",
            Hold::Tracking { .. } => "pending",
            Hold::Cancelled => "cancelled",
            Hold::Idle => "idle",
        };
        Some((peak, duration, quiet, state))
    }

    pub fn pair_report(&self, now: u64, f: &Frame, c: &[u8; 16]) -> Option<PairReport> {
        let trace = &self.pair_tap;
        // A short second contact can be absent in the sampled slots. Only a
        // native two-tap indication may override an otherwise single tap.
        let single = self.peak == 1 && (trace.chip || f.two_tap);
        if (!single && self.peak != 2) || f.slots.iter().any(Option::is_some) {
            return None;
        }
        let duration = now.saturating_sub(self.started);
        let chip = trace.chip || f.two_tap;
        let time = u16::from_le_bytes([c[9], c[10]]) as u64;
        let sensitivity = i32::from(c[5].min(100));
        let base = 12 + sensitivity * 2 / 5;
        // Permit a brief landing/lift excursion by one contact, never a
        // sustained slide or separation. Keep the original curve through 50.
        let radius = if !single
            && !trace.relative
            && trace.moving_slots.count_ones() <= 1
            && trace.excursions <= 2
            && (chip || trace.pair_frames >= 2)
        {
            base + (sensitivity - 50).max(0) * 68 / 50
        } else {
            base
        };
        let reason = if f.invalid
            || self.motion_only
            || trace.interrupted
            || self.dragging
            || (single && (trace.relative || self.single.hold || f.hold || duration < 20))
        {
            PairReason::Invalid
        } else if self.zoomed {
            PairReason::Zoom
        } else if self.scroll_motion {
            PairReason::Scroll
        } else if matches!(self.edge, Edge::Armed) {
            PairReason::Edge
        } else if duration > time {
            PairReason::Timeout
        } else if trace.radius_sq > i64::from(radius).pow(2) {
            PairReason::Motion
        } else if chip {
            PairReason::Chip
        } else if duration >= 20 && (time > 250 || c[5] > 50) {
            PairReason::Assist
        } else {
            PairReason::Unconfirmed
        };
        Some(PairReport {
            excursions: trace.excursions,
            pair_frames: trace.pair_frames,
            extra_frames: trace.extra_frames,
            relative: trace.relative,
            duration,
            radius_sq: trace.radius_sq,
            radius,
            chip,
            reason,
        })
    }

    pub fn update(&mut self, now: u64, f: Frame) -> Option<Output> {
        self.tuned(
            now,
            f,
            &[117, 0, 50, 50, 50, 50, 2, 0, 40, 220, 0, 12, 60, 0, 50, 1],
        )
    }
    pub fn hold_deadline(&self) -> Option<u64> {
        if let Some(t) = self.drag3.gap_until {return Some(t);}
        match self.hold {
            Hold::Tracking { since, .. } => Some(since + HOLD_MS),
            _ => None,
        }
    }

    // A stationary IQS may stop sending frames. The driver also polls this
    // deadline on a quiet bus, without synthesizing a new contact.
    pub fn poll_hold(&mut self, now: u64) -> Option<Output> {
        if self.drag3.gap_until.is_some_and(|t|now>=t) {return self.stop_with("drag_gap");}
        let Hold::Tracking { since, count, .. } = self.hold else {
            return None;
        };
        if now.saturating_sub(since) < HOLD_MS {
            return None;
        }
        // Decide at the original deadline, even on a late timer wakeup.
        // If still moving, keep the swipe for release and stop polling.
        if count == 3 && !self.triple.settled(since + HOLD_MS) {
            self.cancel_hold("moving_at_deadline");
            return None;
        }
        self.hold = Hold::Fired;
        // Reuse the original lookup and Launchpad binding slots.
        Some(if count == 2 {
            Output::Click(Action::Lookup)
        } else {
            Output::Click(Action::ThreeHold)
        })
    }

    pub fn tuned(&mut self, now: u64, f: Frame, c: &[u8; 16]) -> Option<Output> {
        let n = f.slots.iter().flatten().count();
        if matches!(self.hold, Hold::Fired) {
            if n == 0 && !f.invalid {
                *self = Self::default();
            }
            return None;
        }
        // A lift can arrive at the deadline before the timer wakes.
        if !f.invalid
            && c[0] & 1 != 0
            && self.drag3.gap_until.is_none()
            && n < self.peak
            && let Some(out) = self.poll_hold(now)
        {
            if n == 0 {
                *self = Self::default();
            }
            return Some(out);
        }
        let out = self.step(now, f, c);
        if self.blocked || self.peak == 0 {
            return out;
        }
        let reason = if f.invalid { Some("invalid") }
            else if self.dragging { Some("drag") }
            else if self.motion_only { Some("recovery") }
            else if self.scroll_emitted { Some("wheel") }
            else if self.scroll_motion { Some("scroll_motion") }
            else if self.zoomed { Some("zoom") }
            else if matches!(self.edge, Edge::Armed) { Some("edge") }
            else if out.is_some() { Some("other_output") }
            else if n < self.peak { Some("contact_lost") }
            else if self.pair_tap.interrupted { Some("pair_interrupted") }
            else if n == 3 && self.peak == 3 && !self.triple.can_hold() {
                Some(if self.triple.reject_reason.is_empty() {
                    self.triple.hold_reason
                } else { self.triple.reject_reason })
            } else { None };
        if let Some(reason) = reason {
            self.cancel_hold(reason);
        } else if n == 3 && self.peak == 2 {
            // Wait for the existing third-contact confirmation, never fire
            // a two-finger hold during the transition.
            self.hold = Hold::Idle;
        } else if n >= 2 && !matches!(self.hold, Hold::Cancelled) {
            if let Hold::Tracking { slots, count, .. } = self.hold
                && count == n
            {
                // Triple tracks its own calibrated origins, including the
                // first scan during confirmation. Leave pair bounds intact.
                if count == 2 {
                    // Allow one fingertip to settle, but keep the original
                    // two-moving-finger guard for slow pinch and scroll.
                    let mut moving = 0;
                    for (start, current) in slots.iter().zip(f.slots) {
                        let drift = match (*start, current) {
                            (Some(p), Some(q)) => p.delta(q).sq(),
                            (None, None) => continue,
                            _ => { self.cancel_hold("pair_slot_change"); break; }
                        };
                        moving += u8::from(drift > 52 * 52);
                        if drift > PAIR_HOLD_DRIFT * PAIR_HOLD_DRIFT || moving == 2 {
                            self.cancel_hold("pair_drift");
                            break;
                        }
                    }
                }
            } else {
                self.hold = Hold::Tracking {
                    since: now,
                    slots: f.slots,
                    count: n,
                };
            }
        }
        out.or_else(|| self.poll_hold(now))
    }

    fn pan_tick(&mut self, dx: i32, sign: i32, speed: u8) -> i16 {
        let pan = self.pan_rest + dx * sign * i32::from(speed) * 5;
        self.pan_rest = pan % 6400;
        (pan / 6400) as i16
    }

    fn step(&mut self, now: u64, mut f: Frame, c: &[u8; 16]) -> Option<Output> {
        let flags = c[0];
        let time = u16::from_le_bytes([c[9], c[10]]) as u64;
        let limit = 4 + c[5] as i32 * 2 / 5;
        let drag = flags & 4 != 0;
        let lock = drag && flags & 8 != 0;
        if flags & 1 == 0 || (self.locked && !lock) || (self.dragging && !drag && self.drag3.origin.is_none()) {
            return self.stop_with("disabled_or_drag_lock");
        }
        if f.invalid {
            return if f.slots.iter().flatten().count() <= 1 {
                self.glitch("invalid_scan")
            } else {
                self.stop_with("invalid_scan")
            };
        }
        for _ in 0..c[7] {
            f.relative = Point(-f.relative.1, f.relative.0);
            for p in f.slots.iter_mut().flatten() {
                *p = Point(WIDTH - p.1 * WIDTH / HEIGHT, p.0 * HEIGHT / WIDTH)
            }
        }
        if self.dragging && self.drag3.origin.is_some() {
            return self.move_three(now, f.slots, c);
        }
        // A pair can acquire scroll intent before sending a wheel tick.
        // Only defer pair processing if a third contact actually appears.
        const LANDING_MS: u64 = 70;
        const CONFIRM_MS: u64 = 24;
        let pending = self.pair_tap.third.take();
        if self.peak == 2
            && f.slots.iter().flatten().count() == 3
            && !self.dragging
            && !self.motion_only
            && !self.zoomed
            && !self.scroll_emitted
            && !matches!(self.edge, Edge::Armed)
            && self.last.iter().flatten().count() == 2
        {
            let (since, initial) = pending.unwrap_or((now, f.slots));
            let early = since.saturating_sub(self.started) <= LANDING_MS;
            // A replacement contact cannot confirm the original third.
            if self
                .last
                .iter()
                .zip(f.slots)
                .any(|(a, b)| a.is_some() && b.is_none())
                || initial
                    .iter()
                    .zip(f.slots)
                    .any(|(a, b)| a.is_some() != b.is_some())
            {
                return self.stop_with("third_slot_change");
            }
            if (early || !self.scrolling) && now.saturating_sub(since) < CONFIRM_MS {
                self.pair_tap.third = Some((since, initial));
                self.pair_tap.extra_frames = self.pair_tap.extra_frames.saturating_add(1);
                for (prev, slot) in self.last.iter().zip(&mut f.slots) {
                    if prev.is_none() {
                        *slot = None;
                    }
                }
                if early {
                    // Preserve tap rejection on motion if this is a phantom
                    // contact, without letting the pair generate scroll/zoom.
                    self.pair_tap.observe(&f, 2, self.peak, &self.last);
                    return None;
                }
            } else if early {
                // Confirm against the first three-contact scan, including
                // motion already completed during confirmation.
                self.scrolling = false;
                self.triple.track(since, initial, 3, c[8] as i32, 0);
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
                if self.drag_mode {None} else {self.triple.finish()}
            } else if matches!(self.edge, Edge::Armed) {
                Some(Output::Click(Action::Edge))
            } else if let Some(report) = self.pair_report(now, &f, c) {
                matches!(report.reason, PairReason::Chip | PairReason::Assist)
                    .then_some(Output::Click(Action::Right))
            } else if self
                .tap_report(now, &f, c)
                .is_some_and(|r| matches!(r.reason, TapReason::Chip | TapReason::Assist))
            {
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
            || ((self.scrolling || self.zoomed || matches!(self.edge, Edge::Armed)) && n > 2)
        {
            return self.stop_with(if self.motion_only { "recovery" }
                else if n > 3 { "extra_fingers" }
                else if self.dragging { "drag" }
                else if self.scroll_emitted { "wheel" }
                else if self.scrolling { "scroll_intent" }
                else if self.zoomed { "zoom" }
                else { "edge" });
        }
        let first = self.peak == 0;
        if first {
            self.started = now
        }
        if n <= 2 && self.peak <= 2 {
            self.pair_tap.observe(&f, n, self.peak, &self.last);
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
            let out = self.triple.track(now, f.slots, n, c[8] as i32, f.broad);
            if self.drag_mode {
                if n != 3 || self.triple.reject_reason == "too_close" {
                    self.drag3.origin = None;
                    return None;
                }
                return self.begin_three(now, f.slots);
            }
            return out;
        }
        let a = points.next()?;
        if self.peak == 1 {
            self.single.observe(a, &f);
        }
        if n == 2 {
            // Do not compare points from two different pairs (lift and re-touch).
            if last.iter().flatten().count() == 2
                && last
                    .iter()
                    .zip(f.slots)
                    .any(|(p, q)| p.is_some() != q.is_some())
            {
                return self.stop_with("pair_slot_change");
            }
            self.drag_origin = None;
            let b = points.next()?;
            self.vertical.sample(now, [a, b], &last);
            self.horizontal.sample([a, b]);
            let sign = if flags & 64 != 0 { 1 } else { -1 };
            if self.horizontal.active {
                let dx = self.horizontal.delta([a, b]);
                if flags & 32 == 0 { return None; }
                let h = self.pan_tick(dx, sign, c[4]);
                return (h != 0).then_some(Output::Scroll(h, 0));
            }
            // Buffer only chip-reported scroll during arbitration. Cap the
            // deferred amount to about one wheel tick at default gain.
            let pending = self.scroll_start;
            if !self.scrolling && !self.zoomed && flags & 32 != 0 && f.scroll {
                self.scroll_start = Point(
                    (pending.0 + f.relative.0).clamp(-32, 32),
                    (pending.1 + f.relative.1).clamp(-32, 32),
                );
            }
            if self
                .edge
                .consume(now, [a, b], c[11] as i32, &mut self.edge_trace)
            {
                if c[1] & 2 != 0 {
                    self.pair_origin.get_or_insert([a, b]);
                }
                return None;
            }
            // Allow a curved, staggered spread after tentative scroll arbitration,
            // but never steal a wheel event or a native scroll in progress.
            if c[1] & 2 != 0 && !self.zoomed && !self.scroll_motion && !self.scroll_emitted
                && !f.scroll && pending == Point::default() && !self.pair_tap.interrupted
                && let Some([p, q]) = self.pair_origin
            {
                let mut prev = last.iter().flatten();
                if let (Some(pa), Some(pb)) = (prev.next(), prev.next()) {
                    let span = a.delta(b).sq().isqrt() as i32;
                    let growth = span - pa.delta(*pb).sq().isqrt() as i32;
                    if growth >= 16 {
                        self.spread_steps = self.spread_steps.saturating_add(1);
                    } else if growth < -24 {
                        self.spread_steps = 0;
                    }
                    let axis = q.delta(p);
                    let initial = axis.sq().isqrt() as i32;
                    let u = p.delta(a);
                    let v = b.delta(q);
                    let dot = |x: Point, y: Point| i64::from(x.0)*i64::from(y.0) + i64::from(x.1)*i64::from(y.1);
                    // Both fingers must contribute real outward travel. Require
                    // independent growth across scans to reject a slot jump.
                    if growth >= 16 && self.spread_steps >= 3 && span - initial >= 320
                        && initial > 0 && dot(u,v) > 0
                        && dot(u,axis).min(dot(v,axis)) >= 80 * i64::from(initial)
                        && u.delta(v).sq() < i64::from(span - initial).pow(2)
                    {
                        self.zoomed = true;
                        self.scrolling = false;
                        self.pair_origin = Some([a,b]);
                        self.pinch_delta = 0;
                        self.pinch_scans = 0;
                        return Some(Output::Shortcut(11));
                    }
                }
            }
            if (c[1] & 2 != 0 || self.zoomed) && !self.scrolling {
                let Some([p, q]) = self.pair_origin else {
                    self.pair_origin = Some([a, b]);
                    return None;
                };
                let u = a.delta(p);
                let v = b.delta(q);
                // Twice the centroid displacement. Rotation alone must not change span.
                let common_sq = Point(u.0 + v.0, u.1 + v.1).sq();
                let dot = i64::from(u.0) * i64::from(v.0) + i64::from(u.1) * i64::from(v.1);
                let delta = a.delta(b).sq().isqrt() as i32 - p.delta(q).sq().isqrt() as i32;
                let span_sq = i64::from(delta).pow(2);
                let quieter = u.sq().min(v.sq());
                // Require both fingers to move along the separation axis in
                // opposite directions. A stationary finger is not a pinch.
                let axis = q.delta(p);
                let radial = |d: Point, sign: i32| {
                    let along =
                        i64::from(d.0) * i64::from(axis.0) + i64::from(d.1) * i64::from(axis.1);
                    let across =
                        i64::from(d.0) * i64::from(axis.1) - i64::from(d.1) * i64::from(axis.0);
                    along * i64::from(sign) > across.abs()
                };
                let mut prev = last.iter().flatten();
                let da = a.delta(*prev.next()?);
                let db = b.delta(*prev.next()?);
                let same_way =
                    i64::from(da.0) * i64::from(db.0) + i64::from(da.1) * i64::from(db.1) > 0
                        && da.sq().min(db.sq()) >= 4;
                let sign = delta.signum();
                let clear_pinch = delta.abs() >= 40
                    && dot < 0
                    && quieter >= 16 * 16
                    && span_sq >= 4 * common_sq
                    && radial(u, -sign)
                    && radial(v, sign)
                    && radial(da, -sign)
                    && radial(db, sign);
                // Count only increasing separation changes, not repeated
                // snapshots of one jump. Re-arm after each emitted zoom step.
                if clear_pinch {
                    self.pinch_scans = if self.pinch_delta.signum() == sign
                        && delta.abs() > self.pinch_delta.abs()
                    {
                        self.pinch_scans.saturating_add(1)
                    } else {
                        1
                    };
                    self.pinch_delta = delta;
                    if self.pinch_scans >= 3 && delta.abs() >= if self.zoomed { 128 } else { 160 } {
                        self.zoomed = true;
                        self.pair_origin = Some([a, b]);
                        self.pinch_delta = 0;
                        self.pinch_scans = 0;
                        self.scroll_start = Point::default();
                        return Some(Output::Shortcut(if delta > 0 { 11 } else { 12 }));
                    }
                    return None;
                }
                self.pinch_delta = 0;
                self.pinch_scans = 0;
                if self.zoomed || flags & 32 == 0 {
                    return None;
                }
                let native = f.scroll && f.relative != Point::default();
                // Prefer scrolling even with unequal speeds or an early
                // sensor jump. Keep only tiny startup noise undecided.
                let parallel = dot > 0 && common_sq >= 24 * 24 && quieter >= 5 * 5;
                let drifting = common_sq >= 96 * 96 && common_sq > span_sq;
                let scroll_intent = native
                    && (same_way
                        || common_sq >= 12 * 12
                        || (pending != Point::default() && dot >= 0));
                if !(scroll_intent || parallel || drifting) {
                    return None;
                }
                self.scrolling = true;
            }
            // The edge and pinch classifiers have first refusal. Give a late
            // third contact its usual landing window before software scrolling.
            let positions = if flags & 32 != 0 && !self.zoomed && self.axis != Some(false) {
                self.vertical.positions([a, b], !self.scroll_emitted
                    && self.pair_tap.pair_frames >= 3
                    && now.saturating_sub(self.started) > LANDING_MS)
            } else {
                None
            };
            // Retain the third-finger landing window. Only consider a fallback
            // when the native path cannot produce its first tick this scan.
            let chip = if f.scroll { f.relative } else { Point::default() };
            let native_x = chip.0 + pending.0 + self.axis_pending.0;
            let native_pan = self.pan_rest + native_x * sign * i32::from(c[4]) * 5;
            if !self.scroll_emitted && flags & 32 != 0 && c[4] != 0
                && self.axis != Some(true) && positions.is_none() && !self.zoomed
                && now.saturating_sub(self.started) > LANDING_MS
                && native_pan.abs() < 6400 && (chip.1 + pending.1).abs() < 18
            {
                let direction = self.horizontal.claim([a, b]);
                if direction != 0 {
                    self.scrolling = true;
                    self.scroll_motion = true;
                    self.scroll_emitted = true;
                    self.axis = Some(false);
                    self.pan_rest = 0;
                    self.axis_pending = Point::default();
                    self.scroll_start = Point::default();
                    // One initial tick, no catch-up jump.
                    return Some(Output::Scroll((direction * sign) as i16, 0));
                }
            }
            if flags & 32 == 0 || (!f.scroll && pending == Point::default() && positions.is_none()) {
                // A missing chip scroll flag is not a lift. Keep fractional ticks.
                return None;
            }
            self.scroll_start = Point::default();
            let current = chip;
            self.scrolling = true;
            self.scroll_motion |= current != Point::default() || pending != Point::default();
            // H is positive to the right. RMK negates V once on the left.
            let (mut x, mut y) = (current.0 + pending.0, current.1 + pending.1);
            if let Some(dy) = positions {
                self.scroll_motion = true;
                y = dy;
                if flags & 128 != 0 {
                    self.axis = Some(true);
                    self.axis_pending = Point::default();
                    x = 0;
                }
            }
            if flags & 128 != 0 && (x != 0 || y != 0) {
                // Retain sub-threshold movement instead of locking on sensor noise.
                if self.axis.is_none() {
                    x += self.axis_pending.0;
                    y += self.axis_pending.1;
                    let peak = x.abs().max(y.abs());
                    if peak < 8 || (peak < 20 && (x.abs() - y.abs()).abs() < 5) {
                        self.axis_pending = Point(x, y);
                        return None;
                    }
                    self.axis_pending = Point::default();
                    self.axis = Some(y.abs() >= x.abs());
                }
                if self.axis == Some(true) {
                    x = 0
                } else {
                    y = 0
                }
            }
            let h = self.pan_tick(x, sign, c[4]);
            let v = self.vertical.tick(now, y, sign, c[3]);
            let wheel = (h != 0 || v != 0).then_some(Output::Scroll(h, v));
            self.scroll_emitted |= wheel.is_some();
            return wheel;
        }
        if self.peak == 2 {
            self.scroll_start = Point::default();
            self.axis_pending = Point::default();
            self.pair_origin = None;
            self.spread_steps = 0;
            self.pinch_delta = 0;
            self.pinch_scans = 0;
            if !matches!(self.edge, Edge::Armed) {
                if matches!(self.edge, Edge::Watch(..)) {
                    self.edge_trace.verdict = "lift";
                }
                self.edge = Edge::Bypass
            }
            self.pan_rest = 0;
            self.horizontal = horizontal::Horizontal::default();
            self.vertical = vertical::Vertical::default();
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
            return self.glitch("single_slot_change");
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
