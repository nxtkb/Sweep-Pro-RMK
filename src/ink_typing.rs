// TYP1 keeps only aggregate counts in RAM. Time buckets use monotonic seconds,
// so host clock corrections never change speed or inflate active time.
const DAY: u64 = 86_400_000;
pub struct Stats {
    day: Option<u64>,
    tick: u64,
    buckets: [u16; 60],
    keys: u32,
    seconds: u32,
}
#[derive(Debug, PartialEq)]
pub struct Values {
    pub keys: u32,
    pub seconds: u32,
    pub wpm: u32,
}
impl Stats {
    pub const fn new() -> Self {
        Self {
            day: None,
            tick: 0,
            buckets: [0; 60],
            keys: 0,
            seconds: 0,
        }
    }
    fn advance(&mut self, now: u64, local: Option<u64>) {
        if let Some(day) = local.map(|ms| ms / DAY) {
            if self.day.is_some_and(|prev| prev != day) {
                *self = Self::new();
            }
            self.day = Some(day);
        }
        let tick = now / 1000;
        if tick.saturating_sub(self.tick) >= 60 {
            self.buckets.fill(0);
        } else {
            for t in self.tick + 1..=tick {
                self.buckets[(t % 60) as usize] = 0;
            }
        }
        self.tick = tick;
    }
    pub fn press(&mut self, now: u64, local: Option<u64>) -> bool {
        self.advance(now, local);
        let idle = self.buckets.iter().all(|n| *n == 0);
        let slot = &mut self.buckets[(self.tick % 60) as usize];
        if *slot == 0 {
            self.seconds = self.seconds.saturating_add(1);
        }
        *slot = slot.saturating_add(1);
        self.keys = self.keys.saturating_add(1);
        idle
    }
    pub fn snapshot(&mut self, now: u64, local: Option<u64>) -> (Values, Option<u64>) {
        self.advance(now, local);
        let recent: u32 = self.buckets.iter().map(|n| u32::from(*n)).sum();
        let midnight = local.map(|t| now + (DAY - t % DAY));
        let next = if recent > 0 {
            let tick = (now / 5000 + 1) * 5000;
            Some(midnight.map_or(tick, |t| t.min(tick)))
        } else {
            midnight
        };
        (
            Values {
                keys: self.keys,
                seconds: self.seconds,
                wpm: (recent + 2) / 5,
            },
            next,
        )
    }
}

type Pixels = [u8; 19 * 152];
fn dot(out: &mut Pixels, x: usize, y: usize, white: bool) {
    if x >= 152 || y >= 152 {
        return;
    }
    let b = &mut out[y * 19 + x / 8];
    let mask = 128 >> (x % 8);
    if white { *b |= mask } else { *b &= !mask }
}

// Strikes generated with desktop/tools/typing-font.cjs from inkDigits.ts.
// tools/pack-display.py shares ink spans across sizes without scaling glyphs.
fn glyph(out: &mut Pixels, ch: u8, x: usize, y: usize, w: usize, h: usize, white: bool) {
    if ch == b' ' {
        return;
    }
    let data = include_bytes!("fonts/typing.rows");
    let (pool, mut font) = data[2..].split_at(u16::from_le_bytes([data[0], data[1]]) as usize);
    while !font.is_empty() {
        let len = font[3] as usize;
        if font[..3] == [ch, w as u8, h as u8] {
            let mut top = y;
            for pair in font[4..4 + len].chunks_exact(2) {
                let token = u16::from_le_bytes([pair[0], pair[1]]) as usize;
                let bottom = top + (token >> 12) + 1;
                for span in pool[token & 0xfff..].chunks_exact(2) {
                    for row in top..bottom {
                        for col in span[0]..(span[1] & 127) {
                            dot(out, x + col as usize, row, white);
                        }
                    }
                    if span[1] & 128 != 0 {
                        break;
                    }
                }
                top = bottom;
            }
            return;
        }
        font = &font[4 + len..];
    }
    debug_assert!(false, "missing strike {ch} {w} {h}");
}

#[derive(Default)]
struct Text {
    bytes: [u8; 16],
    len: usize,
}
impl Text {
    fn push(&mut self, c: u8) {
        self.bytes[self.len] = c;
        self.len += 1;
    }
    fn number(&mut self, mut n: u32, group: bool) {
        let start = self.len;
        loop {
            if group && (self.len - start) % 4 == 3 {
                self.push(b',');
            }
            self.push(b'0' + (n % 10) as u8);
            n /= 10;
            if n == 0 {
                break;
            }
        }
        self.bytes[start..self.len].reverse();
    }
    fn time(&mut self, sec: u32) {
        if sec < 60 {
            self.number(sec, false);
            self.push(b's');
            return;
        }
        let (big, small, a, b) = if sec >= 3600 {
            ((sec / 3600).min(99), sec / 60 % 60, b'h', b'm')
        } else {
            (sec / 60, sec % 60, b'm', b's')
        };
        self.number(big, false);
        self.push(a);
        self.push(b' ');
        if small < 10 {
            self.push(b'0')
        }
        self.number(small, false);
        self.push(b);
    }
    fn draw(
        &self,
        out: &mut Pixels,
        height: usize,
        limit: usize,
        align: Align,
        y: usize,
        white: bool,
    ) {
        let n = self.len;
        let gap = ((height + 5) / 10).min(limit / (n * 4)).max(1);
        let spacing = gap * (n - 1);
        let budget = limit - spacing;
        let mut widths = [0usize; 16];
        let sizes = &mut widths[..n];
        for (w, c) in sizes.iter_mut().zip(self.bytes) {
            *w = match c {
                b',' => 8,
                b' ' => 6,
                b'h' => 23,
                b'm' => 37,
                b's' => 22,
                _ => 24,
            };
        }
        let units = sizes.iter().sum::<usize>();
        let (num, den) = if height * units <= 36 * budget {
            (height, 36)
        } else {
            (budget, units)
        };
        let scaled = |v: usize| (v * num + den / 2) / den;
        for w in &mut *sizes {
            *w = scaled(*w)
        }
        while sizes.iter().sum::<usize>() > budget {
            let widest = *sizes.iter().max().unwrap();
            for w in &mut *sizes {
                if *w == widest {
                    *w -= 1
                }
            }
        }
        let h = scaled(44).clamp(10, height);
        let width = spacing + sizes.iter().sum::<usize>();
        let mut x = match align {
            Align::Center(mid) => mid - width / 2,
            Align::Right => 143 - width,
            Align::Rate => 76 - (width + 35) / 2,
        };
        if matches!(align, Align::Rate) {
            let label = [
                [99u8, 99, 99, 99, 99, 107, 107, 127, 119, 99],
                [126, 99, 99, 99, 99, 126, 96, 96, 96, 96],
                [99, 119, 127, 107, 107, 99, 99, 99, 99, 99],
            ];
            for (i, letter) in label.iter().enumerate() {
                for (r, bits) in letter.iter().enumerate() {
                    for j in 0..7 {
                        if bits & (64 >> j) != 0 {
                            dot(out, x + width + 8 + i * 10 + j, 71 + r, false)
                        }
                    }
                }
            }
        }
        for (&w, ch) in sizes.iter().zip(self.bytes) {
            glyph(out, ch, x, y - h / 2, w, h, white);
            x += w + gap;
        }
    }
}
enum Align {
    Center(usize),
    Right,
    Rate,
}
pub fn draw(out: &mut Pixels, layout: u8, values: Values) {
    use Align::*;
    let mut keys = Text::default();
    keys.number(values.keys, true);
    let mut time = Text::default();
    time.time(values.seconds);
    let mut rate = Text::default();
    rate.number(values.wpm.min(99999), false);
    match layout {
        0 => {
            rate.draw(out, 48, 95, Rate, 58, false);
            keys.draw(out, 15, 86, Right, 109, false);
            time.draw(out, 15, 86, Right, 135, false);
        }
        1 => {
            rate.draw(out, 54, 136, Center(76), 59, false);
            keys.draw(out, 14, 62, Center(38), 120, false);
            time.draw(out, 14, 62, Center(114), 120, false);
        }
        _ => {
            rate.draw(out, 22, 65, Center(38), 114, false);
            keys.draw(out, 31, 136, Center(76), 47, true);
            time.draw(out, 15, 62, Center(114), 114, false);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offline_minute_and_midnight() {
        let mut s = Stats::new();
        assert!(s.press(0, None));
        for t in [5, 10, 30, 1000] {
            assert!(!s.press(t, None));
        }
        assert_eq!(
            s.snapshot(2000, Some(10000)),
            (
                Values {
                    keys: 5,
                    seconds: 2,
                    wpm: 1
                },
                Some(5000)
            )
        );
        assert_eq!(s.snapshot(60000, None).0.wpm, 0);
        assert_eq!(s.snapshot(61000, None).1, None);
        assert!(s.press(62000, Some(DAY - 121)));
        assert_eq!(s.snapshot(62001, Some(DAY - 120)).1, Some(62121));
        assert_eq!(
            s.snapshot(62121, Some(DAY)).0,
            Values {
                keys: 0,
                seconds: 0,
                wpm: 0
            }
        );
    }
    #[test]
    fn all_strikes() {
        for layout in 0..3 {
            for n in 0..10 {
                for seconds in [0, 11, 60, 661, 3600, 86399] {
                    let mut pixels = [255; 2888];
                    draw(
                        &mut pixels,
                        layout,
                        Values {
                            keys: 10u32.pow(n),
                            seconds,
                            wpm: 10u32.pow(n % 5),
                        },
                    );
                    assert!(pixels.iter().any(|&b| b != 255));
                }
            }
        }
    }
}

#[test]
fn all_typing_strikes_match_original_pixels() {
    let mut font = &include_bytes!("fonts/typing.bin")[..];
    while !font.is_empty() {
        let [ch, w, h] = [font[0] as usize, font[1] as usize, font[2] as usize];
        let pixels = w * (42 * h).div_ceil(36);
        for white in [true, false] {
            let mut expected = [if white { 0 } else { 255 }; 19 * 152];
            let mut actual = expected;
            for i in 0..pixels {
                if font[3 + i / 8] & (128 >> (i % 8)) != 0 {
                    dot(&mut expected, 3 + i % w, 1 + i / w, white);
                }
            }
            glyph(&mut actual, ch as u8, 3, 1, w, h, white);
            assert!(actual == expected, "strike {ch} {w} {h}");
        }
        font = &font[3 + pixels.div_ceil(8)..];
    }
}
