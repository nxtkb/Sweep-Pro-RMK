//! IQS5xx-B000, sections 5, 6 and 8.10. One coherent snapshot, starting
//! at 0x000c. Coordinates and relative motion already include SWITCH_XY.
use crate::{Frame, HEIGHT, Point, WIDTH};
pub const PACKET: usize = 10 + 7 * 5;
pub const SPLIT_FACTOR: u8 = 15;
pub const SETTINGS: &[&[u8]] = &[
    &[0x05, 0x8a, 30],                // I²C timeout
    &[0x05, 0x7a, 0, 9, 0, 9, 0, 25], // active, idle touch, idle intervals (ms)
    &[0x06, 0x69, 4],                 // switch XY, no flips
    &[0x06, 0x6b, SPLIT_FACTOR],      // IQS5xx-B000 §5.7, adjacent finger separation.
    &[0x06, 0x32, 0x0b],              // IIR, MAV, ALP
    &[0x06, 0x37, 5],                 // ZMK bottom beta.
    &[0x06, 0x72, 5],                 // Stationary threshold in sensor pixels.
    &[0x06, 0xb7, 3, 3],              // tap + hold, two-tap + scroll. Leave zoom and swipes off.
    &[0x06, 0xbd, 0, 250],            // additional hold time, after native tap time
    &[0x04, 0x31, 0x80],              // ACK_RESET
    &[0x05, 0x8e, 0x60, 0x07],        // setup complete, watchdog, TP + gesture events
];
#[derive(Debug, Clone, Copy)]
pub struct Sensor {
    pub width: i32,
    pub height: i32,
    rest: Point,
    previous_count: u8,
    measured_range: bool,
    alt_axes: bool,
    next_axes: bool,
}
fn word(p: &[u8]) -> u16 {
    u16::from_be_bytes([p[0], p[1]])
}
impl Sensor {
    pub fn detect(id: [u8; 4], resolution: [u8; 4]) -> Option<Self> {
        let default = match id {
            [0, 40, 0, 15] => (3072, 2048),
            [0, 58, 0, 15] => (2048, 1792),
            _ => return None,
        };
        let (x, y) = (word(&resolution), word(&resolution[2..]));
        let measured_range = (256..=8192).contains(&x) && (256..=8192).contains(&y);
        let (x, y) = if measured_range { (x, y) } else { default };
        Some(Self {
            width: y.into(),
            height: x.into(),
            rest: Point::default(),
            previous_count: 0,
            measured_range,
            alt_axes: false,
            next_axes: false,
        })
    }
    pub fn alternate_axes(&self) -> bool {
        self.alt_axes
    }
    pub fn decode(&mut self, data: &[u8; PACKET]) -> Frame {
        let mut f = Frame {
            // IQS5xx-B000 §8.10.3: bits 3–6 describe the last ATI cycle.
            // They can remain set across many otherwise valid motion reports.
            invalid: data[3] & 0x80 != 0 || data[4] & 6 != 0,
            tap: data[1] & 1 != 0,
            hold: data[1] & 2 != 0,
            two_tap: data[2] & 1 != 0,
            scroll: data[2] & 2 != 0,
            ..Frame::default()
        };
        if self.previous_count != data[5] || data[5] == 0 {
            self.rest = Point::default()
        }
        let first = self.previous_count == 0;
        self.previous_count = data[5];
        // On lift the IC can retain the tap coordinates in the first slot.

        if data[5] == 0 {
            return f;
        }
        // Some firmware reports the resolution registers in output order.
        // Require the entire scan to fit ONE orientation. Never swap the
        // coordinates themselves, or change ABS gain in the middle of a stroke.
        let mut max_x = 0;
        let mut max_y = 0;
        let mut count = 0;
        for p in data[10..].chunks_exact(7).filter(|p| word(&p[4..]) != 0) {
            max_x = max_x.max(i32::from(word(p)));
            max_y = max_y.max(i32::from(word(&p[2..])));
            count += 1;
        }
        let normal = max_x <= self.width && max_y <= self.height;
        let alternate = self.measured_range && max_x <= self.height && max_y <= self.width;
        if !normal && !alternate {
            f.invalid = true;
        }
        if !f.invalid && count == data[5] && normal != alternate {
            self.next_axes = alternate;
        }
        if first {
            self.alt_axes = self.next_axes;
        }
        let (w, h) = if self.alt_axes {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        };
        // Keep the calibrated relative gain independent of ABS orientation.
        // Read signed native REL only on TP_MOVEMENT. Scroll keeps its own scale.
        if data[4] & 1 != 0 || (data[5] > 1 && f.scroll) {
            let x = i32::from(word(&data[6..]) as i16);
            let y = i32::from(word(&data[8..]) as i16);
            if data[5] == 1 {
                f.relative = Point(x, y);
                if x.abs().max(y.abs()) > self.width.max(self.height) {
                    f.invalid = true;
                }
            } else {
                let dx = x * WIDTH + self.rest.0;
                let dy = y * HEIGHT + self.rest.1;
                f.relative = Point(dx / self.width, dy / self.height);
                self.rest = Point(dx % self.width, dy % self.height);
                if (x.abs() > self.width || y.abs() > self.height)
                    && (!self.measured_range || x.abs() > self.height || y.abs() > self.width)
                {
                    f.invalid = true
                }
            }
        }
        for (index, (p, slot)) in data[10..].chunks_exact(7).zip(&mut f.slots).enumerate() {
            if word(&p[4..]) == 0 {
                continue;
            }
            // A broad contact is corroboration only, never a gesture by itself.
            if data[5] == 2 && p[6] >= 3 && word(&p[4..]) >= 600 {
                f.broad |= 1 << index;
            }
            // IQS5xx slot bytes 4..6 = summed signal, byte 6 = channel count.
            if data[5] == 1 {
                f.strength = word(&p[4..]);
                f.area = p[6];
            }
            let x = i32::from(word(p));
            let y = i32::from(word(&p[2..]));
            // Preserve travel across a newly discovered boundary until lift.
            // Do not clamp two distinct contacts to the same edge.
            *slot = Some(Point(x * WIDTH / w, y * HEIGHT / h));
        }
        if f.slots.iter().flatten().count() != usize::from(data[5]) {
            f.invalid = true
        }
        if f.invalid {
            self.rest = Point::default();
            f.relative = Point::default();
        }
        f
    }
}
