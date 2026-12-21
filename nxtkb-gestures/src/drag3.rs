// R40 trial: use the normal three-contact confirmation and stationary hold,
// then take over movement until lift. No HID click precedes the drag.
use super::*;

#[derive(Default)]
pub(super) struct Drag3 {
    pub(super) origin: Option<Slots>,
    previous: Slots,
    since: u64,
    pub(super) gap_until: Option<u64>,
    rest: Point,
}

fn median(mut values: [i32; 3]) -> i32 {
    values.sort_unstable();
    values[1]
}

// Median motion suppresses a single slipping or reassigned contact.
// Never subtract positions belonging to different slots.
fn movement(previous: Slots, current: Slots) -> Option<Point> {
    let mut ds = [Point::default(); 3];
    let mut n = 0;
    for (a, b) in previous.into_iter().zip(current) {
        match (a, b) {
            (Some(a), Some(b)) if n < 3 => {
                ds[n] = b.delta(a);
                n += 1;
            }
            (None, None) => {}
            _ => return None,
        }
    }
    (n == 3).then(|| Point(median(ds.map(|p| p.0)), median(ds.map(|p| p.1))))
}

impl Gestures {
    pub fn with_three_drag(&mut self, now: u64, f: Frame, c: &[u8; 16]) -> Option<Output> {
        self.drag_mode = true;
        self.tuned(now, f, c)
    }

    pub(super) fn begin_three(&mut self, now: u64, slots: Slots) -> Option<Output> {
        if self.drag3.origin.is_none() {
            self.drag3.since = now;
        }
        let origin = *self.drag3.origin.get_or_insert(slots);
        let Some(d) = movement(origin, slots) else {
            return self.stop_with("drag_slots");
        };
        if d.sq() < 38 * 38 || now.saturating_sub(self.drag3.since) < 24 {
            return None;
        }
        // Reject a pinch, a single jumping finger and conflicting motion.
        let mut aligned = 0;
        for (a, b) in origin.into_iter().zip(slots) {
            if let (Some(a), Some(b)) = (a, b) {
                let v = b.delta(a);
                let along = i64::from(v.0) * i64::from(d.0) + i64::from(v.1) * i64::from(d.1);
                if along < -d.sq() / 2 {
                    return None;
                }
                aligned += u8::from(along >= d.sq() / 2);
            }
        }
        if aligned < 2 {
            return None;
        }
        self.drag3.previous = slots;
        self.dragging = true;
        self.cancel_hold("three_drag");
        // Consume initial travel to keep the original crosshair position.
        Some(Output::DragStart(0, 0))
    }

    pub(super) fn move_three(&mut self, now: u64, slots: Slots, c: &[u8; 16]) -> Option<Output> {
        let n = slots.iter().flatten().count();
        if n == 0 {
            *self = Self::default();
            return Some(Output::Release);
        }
        if self.drag3.gap_until.is_some_and(|t| now >= t) || n < 2 || n > 3 {
            return self.stop_with("drag_lift");
        }
        if n == 2 {
            // Ignore a brief merged contact. Timer also releases on a quiet bus.
            self.drag3.gap_until.get_or_insert(now + 65);
            return None;
        }
        let old = core::mem::replace(&mut self.drag3.previous, slots);
        if self.drag3.gap_until.take().is_some() {
            return None;
        }
        let Some(delta) = movement(old, slots) else {
            return self.stop_with("drag_slots");
        };
        if delta.sq() > 350 * 350 {
            return None;
        }
        let speed = i32::from(c[2]) * 2;
        let accel = if c[0] & 2 != 0 {
            100 + delta.travel().min(100)
        } else {
            100
        };
        let gain = speed * accel;
        divided(
            &mut self.drag3.rest,
            Point(delta.0 * gain, delta.1 * gain),
            10000,
            Output::Move,
        )
    }
}
