// CLK1: UTC milliseconds (u64 LE), signed minutes east of UTC (i16 LE).
// Only the page template is persisted. RTC1's monotonic epoch resets on boot.
const MINUTE: u64 = 60_000;
const DAY: u64 = 1440 * MINUTE;
const START: u64 = 946684800000; // 2000-01-01, Saturday
const END: u64 = 4102444800000; // 2100-01-01
type Pixels = [u8; 19 * 152];

#[derive(Clone, Copy)]
pub struct Clock {
    local: u64,
    anchor: u64,
}

impl Clock {
    pub fn sync(packet: &[u8], now: u64) -> Option<Self> {
        if packet.len() != 10 {
            return None;
        }
        let utc = u64::from_le_bytes(packet[..8].try_into().ok()?);
        let offset = i16::from_le_bytes(packet[8..].try_into().ok()?);
        if !(-720..=840).contains(&offset) {
            return None;
        }
        let local = utc.checked_add_signed(i64::from(offset) * MINUTE as i64)?;
        (START..END)
            .contains(&local)
            .then_some(Self { local, anchor: now })
    }

    pub fn time(self, now: u64) -> Option<u64> {
        let local = self.local.checked_add(now.checked_sub(self.anchor)?)?;
        (local < END).then_some(local)
    }

    pub fn next(self, now: u64) -> Option<u64> {
        now.checked_add(MINUTE - self.time(now)? % MINUTE)
    }
}

fn calendar(ms: u64) -> ([usize; 8], usize) {
    let mut days = ((ms - START) / DAY) as usize;
    let weekday = (days + 5) % 7;
    let mut year = 2000;
    loop {
        let span = if year % 4 == 0 { 366 } else { 365 };
        if days < span {
            break;
        }
        days -= span;
        year += 1;
    }
    let mut month = 1;
    for span in [
        31,
        if year % 4 == 0 { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ] {
        if days < span {
            break;
        }
        days -= span;
        month += 1;
    }
    let day = days + 1;
    (
        [
            2,
            0,
            year / 10 % 10,
            year % 10,
            month / 10,
            month % 10,
            day / 10,
            day % 10,
        ],
        weekday,
    )
}

// The desktop rasterizes the localized header and weekdays once. Rows
// 23..115 hold the digit atlas so the preview and device use the same font.
fn blit(
    out: &mut Pixels,
    src: &[u8],
    sx: usize,
    sy: usize,
    w: usize,
    h: usize,
    x: usize,
    y: usize,
) {
    for j in 0..h {
        for i in 0..w {
            if src[(sy + j) * 19 + (sx + i) / 8] & (128 >> ((sx + i) % 8)) == 0 {
                out[(y + j) * 19 + (x + i) / 8] &= !(128 >> ((x + i) % 8));
            }
        }
    }
}

pub fn draw(out: &mut Pixels, src: &[u8], clock: Option<Clock>, now: u64) {
    out.copy_from_slice(src);
    out[23 * 19..115 * 19].fill(255);
    let time = clock.and_then(|c| c.time(now));
    let minutes = ((time.unwrap_or(0) / MINUTE) % 1440) as usize;
    let digits = [
        minutes / 600,
        minutes / 60 % 10,
        minutes % 60 / 10,
        minutes % 10,
    ];
    for (digit, x) in digits.into_iter().zip([6, 37, 87, 118]) {
        if time.is_some() {
            blit(
                out,
                src,
                digit % 5 * 30,
                23 + digit / 5 * 38,
                30,
                38,
                x - 1,
                40,
            );
        } else {
            for y in 56..62 {
                for i in x + 4..x + 24 {
                    out[y * 19 + i / 8] &= !(128 >> (i % 8));
                }
            }
        }
    }
    for y in [50, 67] {
        for j in y..y + 7 {
            out[j * 19 + 9] = 0;
        }
    }
    if let Some(ms) = time {
        let (date, day) = calendar(ms);
        for (digit, x) in date.into_iter().zip([23, 34, 45, 56, 76, 87, 107, 118]) {
            blit(out, src, digit * 12, 99, 12, 16, x, 87);
        }
        for x in [67, 98] {
            blit(out, src, 120, 99, 12, 16, x, 87);
        }
        for y in 115..140 {
            for x in 6 + 20 * day..26 + 20 * day {
                out[y * 19 + x / 8] ^= 128 >> (x % 8);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn packet(utc: u64, zone: i16) -> [u8; 10] {
        let mut bytes = [0; 10];
        bytes[..8].copy_from_slice(&utc.to_le_bytes());
        bytes[8..].copy_from_slice(&zone.to_le_bytes());
        bytes
    }
    #[test]
    fn midnight_and_leap_day() {
        let c = Clock::sync(&packet(1709135999999, 480), 100).unwrap();
        assert_eq!(c.next(100), Some(101));
        assert_eq!(
            calendar(c.time(101).unwrap()),
            ([2, 0, 2, 4, 0, 2, 2, 9], 3)
        );
        assert_eq!(
            calendar(c.time(101 + DAY).unwrap()),
            ([2, 0, 2, 4, 0, 3, 0, 1], 4)
        );
        assert_eq!(c.next(101 + DAY), Some(101 + DAY + MINUTE));
        let west = Clock::sync(&packet(1735689600000, -300), 0).unwrap();
        assert_eq!(
            calendar(west.time(0).unwrap()),
            ([2, 0, 2, 4, 1, 2, 3, 1], 1)
        );
        assert_eq!(
            calendar(west.time(300 * MINUTE).unwrap()),
            ([2, 0, 2, 5, 0, 1, 0, 1], 2)
        );
    }
    #[test]
    fn reject_bad_packets_and_reset() {
        for bytes in [
            packet(0, 0),
            packet(START, 841),
            packet(START, -721),
            packet(END, 0),
            packet(u64::MAX, 60),
        ] {
            assert!(Clock::sync(&bytes, 0).is_none());
        }
        assert!(Clock::sync(&[0; 9], 0).is_none());
        let c = Clock::sync(&packet(START, 0), 100).unwrap();
        assert_eq!(c.next(99), None);
        let mut a = [255; 2888];
        draw(&mut a, &[255; 2888], None, 0);
        let mut b = a;
        draw(&mut b, &[255; 2888], Some(c), 100);
        assert_ne!(a, b);
        assert_eq!(b[120 * 19 + 14], 0);
    }
}
