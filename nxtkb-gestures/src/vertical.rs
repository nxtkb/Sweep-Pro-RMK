//! Fine vertical scrolling. The IQS scroll flag may arrive hundreds of
//! milliseconds after both contacts start moving, or not arrive at all.
use super::Point;

#[derive(Default)]
pub(super) struct Vertical {
    origin: Option<[Point; 2]>,
    pub(super) using_positions: bool,
    rest: i32,
    last_tick: Option<u64>,
    sample_ms: Option<u64>,
    pub(super) rate: i32,
    confirmed: i32,
    deferred: i32,
}

impl Vertical {
    // Estimate speed from the common vertical travel of both fingers, not
    // from a delayed IQS wheel packet or the user's scroll speed setting.
    pub fn sample(&mut self, now: u64, pair: [Point; 2], last: &super::Slots) {
        self.origin.get_or_insert(pair);
        let Some(t) = self.sample_ms.replace(now) else {
            return;
        };
        let dt = now.saturating_sub(t);
        let mut contacts = last.iter().flatten();
        let rate = match (contacts.next(), contacts.next()) {
            (Some(a), Some(b)) if (5..=55).contains(&dt) => {
                let dy = pair[0].1 - a.1;
                let other = pair[1].1 - b.1;
                if dy.signum() == other.signum() && (dy - other).abs() <= 128 {
                    dy.signum() * dy.abs().min(other.abs()) * 1000 / dt as i32
                } else {
                    0
                }
            }
            _ => 0,
        };
        // One spurious jump cannot accelerate a stroke. Brake on reversal.
        self.confirmed = if rate.signum() == self.rate.signum() && rate.abs() <= self.rate.abs() * 3
        {
            rate.signum() * rate.abs().min(self.rate.abs())
        } else {
            0
        };
        self.rate = rate;
    }

    // Use a fixed landing reference so a stationary pair cannot accumulate
    // jitter into travel. Only take over before an actual native wheel event.
    pub fn positions(&mut self, pair: [Point; 2], allow_start: bool) -> Option<i32> {
        let [p, q] = self.origin?;
        let u = pair[0].delta(p);
        let v = pair[1].delta(q);
        let dy = (u.1 + v.1) / 2;
        if !self.using_positions {
            if !allow_start
                || self.last_tick.is_some()
                || dy.abs() < 60
                || u.1.signum() != v.1.signum()
                || u.1.abs().min(v.1.abs()) < dy.abs() / 2
                || 3 * (u.0.abs() + v.0.abs()) > 4 * dy.abs()
            {
                return None;
            }
            self.using_positions = true;
            self.rest = 0;
            // A fast pair can travel far during third-finger arbitration.
            // Only recover confirmed motion, and only while still moving.
            if self.confirmed * dy.signum() > 1000 {
                self.deferred = dy.signum() * (dy.abs() - 60).min(480);
            }
        }
        // Once claimed, never add the IC's delayed relative reports to this
        // stroke. Rebase on a contact jump rather than replaying it.
        self.origin = Some(pair);
        if self.last_tick.is_some() && (u.1 - v.1).abs() > 128 {
            self.rest = 0;
            self.deferred = 0;
            return Some(0);
        }
        if self.last_tick.is_some() && self.deferred != 0 {
            if self.confirmed * dy.signum() <= 1000 || self.deferred.signum() != dy.signum() {
                self.deferred = 0;
            } else {
                // Ramp recovery with velocity, at most 60% of live travel.
                let budget = dy.abs() * (self.confirmed.abs() - 1000).min(6000) / 10000;
                let extra = dy.signum() * self.deferred.abs().min(budget);
                self.deferred -= extra;
                return Some(dy + extra);
            }
        }
        Some(dy)
    }

    pub fn tick(&mut self, now: u64, travel: i32, sign: i32, speed: u8) -> i16 {
        let dy = travel * sign;
        if dy == 0 || speed == 0 {
            return 0;
        }
        // Start independently of cruising speed. Drop startup surplus so
        // initial buffered reports cannot cause a second, delayed jump.
        let Some(previous) = self.last_tick else {
            self.rest += dy;
            if !self.using_positions && self.rest.abs() < 18 {
                return 0;
            }
            let sign = self.rest.signum();
            self.rest = 0;
            self.last_tick = Some(now);
            return sign as i16;
        };
        // Gain in percent. At 1,000 / 1,720 / 3,400 / 7,000 logical
        // units per second the multipliers are 1 / 1.3 / 2 / 3.5.
        let rate = self.confirmed * travel.signum();
        let gain = 100 + ((rate - 1000) / 24).clamp(0, 250);
        let step = if self.using_positions { 160 } else { 96 } * 50 * 100;
        if self.rest.abs() >= step && self.rest.signum() != dy.signum() {
            self.rest = 0;
        }
        // Keep fine scrolling at R27 cadence. A confirmed fast stroke can
        // emit several detents per scan, but never queue a burst for later.
        let cap = match gain {
            100..=149 => 1,
            150..=219 => 2,
            220..=279 => 3,
            _ => 4,
        };
        let spacing = if gain == 100 { 24 } else { 5 };
        let delta = dy.saturating_mul(i32::from(speed) * gain);
        self.rest = self.rest.saturating_add(delta).clamp(-4 * step, 4 * step);
        if self.rest.abs() < step || now.saturating_sub(previous) < spacing {
            return 0;
        }
        let ticks = (self.rest / step).clamp(-cap, cap);
        self.rest %= step;
        self.last_tick = Some(now);
        ticks as i16
    }
}

/// Track consecutive, fast ticks rather than treating one detent as a fling.
#[derive(Default)]
pub struct Coast {
    last: Option<(u64, i16, i16)>,
    streak: u8,
    frequency: u32,
    last_speed: Option<u32>,
}

impl Coast {
    pub fn observe(&mut self, now: u64, x: i16, y: i16) {
        if let Some((t, _, v)) = self.last
            && y != 0
            && v.signum() == y.signum()
            && now.saturating_sub(t) <= 55
        {
            let hz = u32::from(y.unsigned_abs()) * 1000 / now.saturating_sub(t).max(8) as u32;
            self.frequency = if self.streak == 1 {
                hz
            } else {
                (self.frequency + hz) / 2
            };
            self.streak = self.streak.saturating_add(1);
        } else {
            self.frequency = 0;
            self.streak = 1;
        }
        self.last = Some((now, x, y));
    }

    // Even a reversal too small to emit a wheel tick must stop a fling.
    pub fn brake(&mut self, rate: i32) {
        if self
            .last
            .is_some_and(|(_, _, y)| y != 0 && i32::from(y.signum()) != rate.signum())
        {
            *self = Self::default();
        }
        self.last_speed = Some(rate.unsigned_abs());
    }

    pub fn release(&mut self, now: u64) -> Option<(i16, i16, u8)> {
        let speed = self.last_speed.take();
        let (t, x, y) = self.last.take()?;
        let age = now.saturating_sub(t);
        if y != 0 && self.streak >= 3 && age < 50 {
            // Use both wheel cadence and finger speed. A high slider
            // setting alone should never turn a slow lift into a long fling.
            let limit = speed.map_or(8, |v| (v / 800).clamp(1, 8));
            let count = (self.frequency / 25).clamp(1, limit) as u8;
            let count = if age > 32 { 1 } else { count };
            Some((x.signum(), y.signum(), count))
        } else if x != 0 && age < 75 {
            Some((x.signum(), 0, 3))
        } else {
            None
        }
    }
}

/// Timed single detents, spaced progressively farther apart after lift.
/// No catch-up bursts when the transport or sensor stalls.
pub struct Glide {
    due: u64,
    gap: u64,
    x: i16,
    y: i16,
    pub remaining: u8,
}

impl Glide {
    pub fn new(now: u64, x: i16, y: i16, remaining: u8) -> Self {
        let gap = if y == 0 || remaining == 1 { 26 } else { 18 };
        Self {
            due: now + gap,
            gap,
            x,
            y,
            remaining,
        }
    }

    pub fn wait_ms(&self, now: u64) -> u64 {
        self.due.saturating_sub(now).max(1)
    }

    pub fn poll(&mut self, now: u64, touched: bool) -> Option<super::Output> {
        if touched || now > self.due + 75 {
            self.remaining = 0;
        }
        if self.remaining == 0 || now < self.due {
            return None;
        }
        self.remaining -= 1;
        self.gap = if self.y == 0 { 32 } else { self.gap + 7 };
        self.due = now + self.gap;
        Some(super::Output::Scroll(self.x, self.y))
    }

    pub fn vertical_ticks(&self) -> u8 {
        if self.y == 0 { 0 } else { self.remaining }
    }
}
