// NXTKB fixed6x12 ASCII followed by the 7x10 LINKS title glyphs.
const FONT: &[u8; 1190] = include_bytes!("fonts/links.bin");
struct Canvas<'a>(&'a mut [u8; 2888]);
impl Canvas<'_> {
    fn rect(&mut self, x: usize, y: usize, w: usize, h: usize, white: bool) {
        for row in y..y + h {
            for col in x..x + w {
                let b = &mut self.0[row * 19 + col / 8];
                let mask = 128 >> (col % 8);
                if white { *b |= mask } else { *b &= !mask }
            }
        }
    }
    fn glyph(&mut self, x: usize, y: usize, rows: &[u8], width: usize, white: bool) {
        for (r, b) in rows.iter().enumerate() {
            for c in 0..width {
                if b & (1 << (width - 1 - c)) != 0 {
                    self.rect(x + c, y + r, 1, 1, white)
                }
            }
        }
    }
    fn text(&mut self, x: usize, y: usize, s: &[u8], white: bool) {
        for (i, ch) in s.iter().enumerate() {
            let offset = (ch.clamp(&32, &126) - 32) as usize * 12;
            self.glyph(x + i * 6, y - 6, &FONT[offset..offset + 12], 6, white);
        }
    }
}
pub fn draw(frame: &mut [u8; 2888], b: &[u8; 16], names: &[[u8; 24]; 5]) {
    frame.fill(255);
    let mut c = Canvas(frame);
    c.rect(0, 0, 152, 24, false);
    for i in 0..5 {
        c.glyph(8 + i * 9, 7, &FONT[1140 + i * 10..1150 + i * 10], 7, true);
    }
    let mut title = *b"BT 0/5";
    title[3] += b[9].count_ones() as u8;
    c.text(108, 12, &title, true);
    let active = match b[7] {
        2 => 0,
        1 => 1 + b[6],
        _ => 255,
    };
    for i in 0..6usize {
        let y = 33 + 18 * i;
        let input = active == i as u8;
        let wait = i > 0 && b[7] == 0 && b[6] + 1 == i as u8;
        if input {
            c.rect(4, y - 8, 144, 17, false)
        }
        let label = if i == 0 {
            *b"USB"
        } else {
            [b'B', b'T', 48 + i as u8]
        };
        c.text(8, y, &label, input);
        let mut timing = *b"ON 000ms";
        let status: &[u8] = if i == 0 {
            if input {
                b"IN"
            } else if b[15] & 1 != 0 {
                b"ON"
            } else {
                b"OFF"
            }
        } else if b[8] & (1 << (i - 1)) != 0 {
            if input {
                timing[0] = b'I'
            }
            let ms = (u16::from(b[9 + i]) * 5 + 2) / 4;
            if ms == 0 {
                &timing[..2]
            } else {
                timing[3] = 48 + (ms / 100) as u8;
                timing[4] = 48 + (ms / 10 % 10) as u8;
                timing[5] = 48 + (ms % 10) as u8;
                let skip = if ms < 10 {
                    2
                } else if ms < 100 {
                    1
                } else {
                    0
                };
                timing.copy_within(0..3, skip);
                &timing[skip..]
            }
        } else if wait {
            b"WAIT"
        } else if b[9] & (1 << (i - 1)) != 0 {
            b"PAIRED"
        } else {
            b"FREE"
        };
        if i > 0 && (b[8] | b[9]) & (1 << (i - 1)) != 0 {
            let raw = &names[i - 1];
            let name = &raw[..raw.iter().position(|&v| v == 0).unwrap_or(24)];
            let mut short = [0; 11];
            let max = (17 - status.len()).min(11);
            let text = if name.is_empty() || !name.iter().all(|v| (32..127).contains(v)) {
                b"Device" as &[u8]
            } else if name.len() > max {
                short[..max].copy_from_slice(&name[..max]);
                short[max - 1] = b'~';
                &short[..max]
            } else {
                name
            };
            c.text(36, y, text, input);
        }
        if wait {
            c.rect(113, y - 7, 31, 15, false)
        }
        c.text(
            if wait { 117 } else { 144 - status.len() * 6 },
            y,
            status,
            input || wait,
        );
        if i < 5 && !input && active != i as u8 + 1 {
            c.rect(8, y + 9, 136, 1, false)
        }
    }
    c.rect(5, 133, 142, 2, false);
    let mut live = *b"LIVE 0/0";
    live[5] += b[8].count_ones() as u8;
    live[7] += b[4];
    c.text(8, 143, &live, false);
    c.text(
        96,
        143,
        if b[15] & 2 != 0 {
            b"USB AUTO"
        } else {
            b"USB MAN."
        },
        false,
    );
}

#[test]
fn hidden_names_and_interval_limits() {
    let mut b = [0; 16];
    b[4] = 3;
    b[9] = 2;
    let mut frame = [0; 2888];
    let mut names = [[0; 24]; 5];
    draw(&mut frame, &b, &names);
    let blank = frame;
    names[0].fill(b'A');
    draw(&mut frame, &b, &names);
    assert_eq!(frame, blank);
    names[1].fill(b'B');
    draw(&mut frame, &b, &names);
    assert_ne!(frame, blank);
    b[8] = 2;
    for units in [0, 6, 12, 24, 255] {
        b[11] = units;
        draw(&mut frame, &b, &names);
    }
}
