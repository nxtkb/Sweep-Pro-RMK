pub const CONTACTS: usize = 5;
const WIDTH: u16 = 2048;
const HEIGHT: u16 = 3072;
const TAP_MS: u64 = 220;
const SECOND_FINGER_MS: u64 = 95;
const TAP_TRAVEL_SQ: i64 = 48 * 48;
const MIN_SPAN_SQ: i64 = 3 * 80 * 80;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point(pub u16, pub u16);

pub fn orient(raw: Point, max: (u16, u16)) -> Point {
    fn scale(value: u16, max: u16, extent: u16) -> u16 {
        (u32::from(value.min(max)) * u32::from(extent) / u32::from(max.max(1))) as u16
    }
    // ZMK used SWITCH_XY without flips. RMK RawTouch starts with FLIP_X instead.
    Point(
        scale(raw.1, max.1, WIDTH),
        scale(max.0.saturating_sub(raw.0), max.0, HEIGHT),
    )
}

type Frame = [Option<Point>; CONTACTS];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    Move(i16, i16),
    Tap(u8),
    Pinch {
        opening: bool,
        before: i64,
        after: i64,
    },
    NoPinch(u32),
}

#[derive(Default)]
pub struct Gestures {
    started_ms: u64,
    maximum: u32,
    previous: Frame,
    origins: Frame,
    tap_cancelled: bool,
    triple: Option<(u8, i64)>,
    triple_closed: bool,
    pinch_sent: bool,
}

fn mask(frame: &Frame) -> u8 {
    frame
        .iter()
        .enumerate()
        .fold(0, |mask, (i, p)| mask | (u8::from(p.is_some()) << i))
}

fn distance_sq(a: Point, b: Point) -> i64 {
    let x = i64::from(a.0) - i64::from(b.0);
    let y = i64::from(a.1) - i64::from(b.1);
    x * x + y * y
}

fn spread_sq(frame: &Frame) -> i64 {
    let mut sum = 0;
    for (i, a) in frame.iter().enumerate() {
        if let Some(a) = a {
            for b in frame[..i].iter().flatten() {
                sum += distance_sq(*a, *b);
            }
        }
    }
    sum
}

impl Gestures {
    pub fn update(&mut self, now: u64, frame: Frame) -> Option<Output> {
        let slots = mask(&frame);
        let count = slots.count_ones();
        let elapsed = now.saturating_sub(self.started_ms);
        if count == 0 {
            let output = if self.maximum >= 3 && !self.pinch_sent {
                Some(Output::NoPinch(self.maximum))
            } else if (1..=2).contains(&self.maximum) && !self.tap_cancelled && elapsed <= TAP_MS {
                Some(Output::Tap(self.maximum as u8))
            } else {
                None
            };
            *self = Self::default();
            return output;
        }
        if self.maximum == 0 {
            self.started_ms = now;
        } else if self.maximum == 1 && count == 2 && elapsed > SECOND_FINGER_MS {
            self.tap_cancelled = true;
        }
        self.maximum = self.maximum.max(count);
        for (i, p) in frame.iter().enumerate() {
            if let Some(p) = p {
                if let Some(origin) = self.origins[i] {
                    if self.previous[i].is_none() || distance_sq(*p, origin) > TAP_TRAVEL_SQ {
                        self.tap_cancelled = true;
                    }
                } else {
                    self.origins[i] = Some(*p);
                }
            }
        }
        if mask(&self.origins).count_ones() > self.maximum {
            self.tap_cancelled = true;
        }

        let mut output = None;
        if count == 1 && self.maximum == 1 {
            let i = slots.trailing_zeros() as usize;
            if let (Some(old), Some(new)) = (self.previous[i], frame[i]) {
                let dx = new.0 as i16 - old.0 as i16;
                let dy = new.1 as i16 - old.1 as i16;
                if dx != 0 || dy != 0 {
                    output = Some(Output::Move(dx, dy));
                }
            }
        }

        if (count != 3 && self.triple.is_some()) || count > 3 {
            self.triple_closed = true;
        }
        if count == 3 && !self.triple_closed && !self.pinch_sent {
            let span = spread_sq(&frame);
            match self.triple {
                None if span >= MIN_SPAN_SQ => self.triple = Some((slots, span)),
                None => {}
                Some((same_slots, _)) if slots != same_slots => self.triple_closed = true,
                Some((_, start)) => {
                    // 12% change in RMS separation, compared in squared units.
                    let opening = span * 10_000 >= start * 12_544;
                    let closing = span * 10_000 <= start * 7_744;
                    if opening || closing {
                        self.pinch_sent = true;
                        output = Some(Output::Pinch {
                            opening,
                            before: start,
                            after: span,
                        });
                    }
                }
            }
        }
        self.previous = frame;
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(coords: &[(u16, u16)]) -> Frame {
        core::array::from_fn(|i| coords.get(i).map(|&(x, y)| Point(x, y)))
    }

    #[test]
    fn orientation_normalizes_both_sensor_ranges() {
        for max in [(1280, 1792), (2048, 3072)] {
            assert_eq!(orient(Point(max.0, 0), max), Point(0, 0));
            assert_eq!(orient(Point(0, max.1), max), Point(WIDTH, HEIGHT));
            assert_eq!(orient(Point(max.0 / 2, max.1 / 2), max), Point(1024, 1536));
        }
    }

    #[test]
    fn left_click_and_movement_do_not_turn_a_swipe_into_a_click() {
        let mut g = Gestures::default();
        assert_eq!(g.update(10, frame(&[(100, 100)])), None);
        assert_eq!(g.update(60, frame(&[])), Some(Output::Tap(1)));
        assert_eq!(g.update(100, frame(&[(100, 100)])), None);
        assert_eq!(
            g.update(140, frame(&[(150, 165)])),
            Some(Output::Move(50, 65))
        );
        assert_eq!(g.update(150, frame(&[])), None);
    }

    #[test]
    fn two_finger_tap_uses_one_right_click_even_with_separate_lifts() {
        let mut g = Gestures::default();
        assert_eq!(g.update(10, frame(&[(100, 100)])), None);
        assert_eq!(g.update(30, frame(&[(100, 100), (300, 300)])), None);
        assert_eq!(g.update(70, frame(&[(102, 102)])), None);
        assert_eq!(g.update(80, frame(&[])), Some(Output::Tap(2)));
        assert_eq!(g.update(90, frame(&[])), None);
    }

    #[test]
    fn hold_or_motion_with_two_fingers_is_not_a_tap() {
        let mut g = Gestures::default();
        assert_eq!(g.update(10, frame(&[(100, 100), (300, 300)])), None);
        assert_eq!(g.update(80, frame(&[(200, 100), (400, 300)])), None);
        assert_eq!(g.update(95, frame(&[])), None);
        assert_eq!(g.update(100, frame(&[(100, 100)])), None);
        assert_eq!(g.update(230, frame(&[(100, 100), (300, 300)])), None);
        assert_eq!(g.update(245, frame(&[])), None);
    }

    #[test]
    fn each_three_finger_session_makes_at_most_one_open_or_close() {
        let mut g = Gestures::default();
        let rest = frame(&[(200, 200), (600, 200), (400, 600)]);
        let closed = frame(&[(300, 300), (500, 300), (400, 500)]);
        let open = frame(&[(100, 100), (700, 100), (400, 700)]);
        g.update(10, rest);
        assert!(matches!(
            g.update(50, closed),
            Some(Output::Pinch { opening: false, .. })
        ));
        assert_eq!(g.update(65, open), None);
        assert_eq!(g.update(85, frame(&[])), None);
        g.update(100, rest);
        assert!(matches!(
            g.update(130, open),
            Some(Output::Pinch { opening: true, .. })
        ));
        assert_eq!(g.update(170, closed), None);
        assert_eq!(g.update(180, frame(&[])), None);
    }

    #[test]
    fn translation_contact_replacement_and_four_fingers_are_not_pinches() {
        let mut g = Gestures::default();
        let rest = frame(&[(200, 200), (600, 200), (400, 600)]);
        let mut changed = frame(&[(200, 200), (600, 200), (400, 400)]);
        changed[3] = changed[2].take();
        assert_eq!(g.update(10, rest), None);
        assert_eq!(
            g.update(50, frame(&[(200, 500), (600, 500), (400, 900)])),
            None
        );
        assert_eq!(g.update(70, changed), None);
        assert_eq!(g.update(90, frame(&[])), Some(Output::NoPinch(3)));
        g.update(
            100,
            frame(&[(200, 200), (600, 200), (400, 600), (800, 800)]),
        );
        assert_eq!(g.update(115, rest), None);
        assert_eq!(g.update(130, frame(&[])), Some(Output::NoPinch(4)));
    }

    #[test]
    fn tiny_stationary_cluster_is_not_a_false_close() {
        let mut g = Gestures::default();
        let tight = frame(&[(100, 100), (102, 100), (100, 104)]);
        assert_eq!(g.update(10, tight), None);
        assert_eq!(g.update(20, tight), None);
        assert_eq!(g.update(30, frame(&[])), Some(Output::NoPinch(3)));
    }
}
