use crate::screen_assets::{Glyph, LOGO, MODIFIERS, STATUS, SYMBOLS, TITLE};

pub const SIDE: usize = 152;
pub const STRIDE: usize = SIDE / 8;
pub const FRAME_SIZE: usize = SIDE * STRIDE;
pub const LABELS: [&str; 6] = ["DEF", "WIN", "NUM", "SYM", "FUN", "MOUSE"];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct VisualState {
    pub usb: bool,
    pub usb_selected: bool,
    pub ble_connected: bool,
    pub ble_profile: u8,
    pub battery: Option<u8>,
    pub layer: u8,
    pub caps: bool,
    pub mods: u8,
    pub right_connected: bool,
}

pub struct Frame(pub [u8; FRAME_SIZE]);

impl Frame {
    fn pixel(&mut self, x: i32, y: i32) {
        if (0..SIDE as i32).contains(&x) && (0..SIDE as i32).contains(&y) {
            self.0[y as usize * STRIDE + x as usize / 8] &= !(0x80 >> (x as usize % 8));
        }
    }

    fn line(&mut self, x: i32, y: i32, width: i32) {
        for i in 0..width {
            self.pixel(x + i, y);
        }
    }

    fn glyph(&mut self, x: i32, y: i32, font: &[(u32, Glyph)], code: u32) -> i32 {
        let Some((_, g)) = font.iter().find(|(id, _)| *id == code) else {
            return 0;
        };
        for (row, bits) in g.rows.iter().enumerate() {
            for col in 0..g.width {
                if bits & (1 << col) != 0 {
                    self.pixel(x + g.x + col as i32, y + g.y + row as i32);
                }
            }
        }
        g.advance
    }

    fn width(font: &[(u32, Glyph)], text: &str) -> i32 {
        text.chars()
            .filter_map(|ch| font.iter().find(|(id, _)| *id == ch as u32))
            .map(|(_, glyph)| glyph.advance)
            .sum()
    }

    fn text(&mut self, mut x: i32, y: i32, font: &[(u32, Glyph)], text: &str) {
        for ch in text.chars() {
            x += self.glyph(x, y, font, ch as u32);
        }
    }

    pub fn render(&mut self, state: VisualState) {
        self.0.fill(0xff);
        let usb = state.usb;
        let ble_x = if usb { 19 } else { 0 };
        if usb {
            self.glyph(0, 3, SYMBOLS, 0xf287);
        }
        self.glyph(ble_x, 3, SYMBOLS, 0xf293);
        let marker = if state.ble_connected { 0xf00c } else { 0xf068 };
        self.glyph(ble_x + 12, -1, SYMBOLS, marker);
        self.glyph(
            ble_x + 12,
            10,
            STATUS,
            u32::from(b'1') + u32::from(state.ble_profile),
        );
        let usb_selected = usb && state.usb_selected;
        self.line(if usb_selected { 2 } else { ble_x + 2 }, 23, 8);

        if let Some(battery) = state.battery {
            let icon = match battery {
                96..=100 => 0xf240,
                66..=95 => 0xf241,
                36..=65 => 0xf242,
                6..=35 => 0xf243,
                _ => 0xf244,
            };
            let digits = [
                b'0' + battery / 100,
                b'0' + battery / 10 % 10,
                b'0' + battery % 10,
                b'%',
            ];
            let skip = if battery >= 100 {
                0
            } else if battery >= 10 {
                1
            } else {
                2
            };
            let text = core::str::from_utf8(&digits[skip..]).unwrap();
            let width = Self::width(STATUS, text);
            let x = SIDE as i32 - width - if usb && battery > 0 { 9 } else { 0 };
            self.glyph(x - 18, 0, STATUS, icon);
            self.text(x, 0, STATUS, text);
            if usb && battery > 0 {
                self.glyph(SIDE as i32 - 8, 0, STATUS, 0xf0e7);
            }
        }

        for y in 0..30 {
            for x in 0..30 {
                if LOGO[y * 4 + x / 8] & (0x80 >> (x % 8)) != 0 {
                    self.pixel(61 + x as i32, 34 + y as i32);
                }
            }
        }
        let right = if state.right_connected {
            0xf00c
        } else {
            0xf00d
        };
        for (x, code) in [(56, 0xf11c), (73, 0xf068), (86, right)] {
            self.glyph(x, 70, SYMBOLS, code);
        }
        let name = "Sweep Pro";
        self.text(
            (SIDE as i32 - Self::width(TITLE, name)) / 2,
            96,
            TITLE,
            name,
        );
        let layer = LABELS.get(state.layer as usize).copied().unwrap_or("DEF");
        self.text(0, 137, STATUS, layer);
        self.glyph(69, 136, STATUS, u32::from(b'A'));
        for (x, code, mask) in [
            (83, 0x2325, 0x44),
            (104, 94, 0x11),
            (119, 0x2318, 0x88),
            (136, 0x21e7, 0x22),
        ] {
            self.glyph(x, 137, MODIFIERS, code);
            self.glyph(x + 1, 137, MODIFIERS, code);
            if state.mods & mask != 0 {
                self.line(x + 2, 134, 9);
            }
        }
        if state.caps {
            self.line(70, 134, 8);
        }
    }
}
