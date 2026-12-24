// The same renderer is compiled for nRF52840, desktop and WebAssembly.
// NXTKB desktop/tools/ink-home.mjs generates both sets of 1-bit tiles.
use embedded_graphics::{
    image::{Image, ImageRaw},
    pixelcolor::BinaryColor,
    prelude::*,
};

pub const SIDE: usize = 152;
pub const STRIDE: usize = SIDE / 8;
pub const FRAME_SIZE: usize = SIDE * STRIDE;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct VisualState {
    pub usb: bool,
    pub usb_selected: bool,
    pub ble_connected: bool,
    pub ble_bonded: bool,
    pub ble_profile: u8,
    pub online: u8,
    pub battery: Option<u8>,
    pub right_battery: Option<u8>,
    pub right_charging: bool,
    pub layer: u8,
    pub caps: bool,
    pub mods: u8,
    pub right_connected: bool,
}

pub struct Frame(pub [u8; FRAME_SIZE]);
impl OriginDimensions for Frame {
    fn size(&self) -> Size {
        Size::new(SIDE as u32, SIDE as u32)
    }
}
impl DrawTarget for Frame {
    type Color = BinaryColor;
    type Error = core::convert::Infallible;
    fn draw_iter<I: IntoIterator<Item = Pixel<BinaryColor>>>(
        &mut self,
        pixels: I,
    ) -> Result<(), Self::Error> {
        for Pixel(Point { x, y }, color) in pixels {
            let (x, y) = (x as usize, y as usize);
            if x < SIDE && y < SIDE {
                let byte = &mut self.0[y * STRIDE + x / 8];
                let mask = 128 >> (x % 8);
                if color.is_on() {
                    *byte |= mask;
                } else {
                    *byte &= !mask;
                }
            }
        }
        Ok(())
    }
}
#[path = "battery_tiles.rs"]
mod battery_tiles;

impl Frame {
    fn tile(&mut self, sheet: &[u8], idx: usize, (w, h): (usize, usize), x: i32, y: i32) {
        let len = w * h / 8;
        let raw = ImageRaw::<BinaryColor>::new(&sheet[idx * len..(idx + 1) * len], w as u32);
        Image::new(&raw, Point::new(x, y)).draw(self).unwrap();
    }
    pub fn render(&mut self, s: VisualState) {
        self.0.fill(255);
        let source = if !s.usb {
            0
        } else if s.usb_selected {
            2
        } else {
            1
        };
        let link = if s.ble_connected {
            2
        } else {
            usize::from(s.ble_bonded)
        };
        self.tile(
            include_bytes!("u3b/output.bin"),
            (source * 3 + link) * 5 + s.ble_profile.min(4) as usize,
            (48, 24),
            0,
            0,
        );

        // Five ticks under the output tile; a taller tick marks the input host.
        for i in 0..5u8 {
            let connected = s.online & (1 << i) != 0;
            let selected = i == s.ble_profile && !s.usb_selected;
            for y in (if selected { 25 } else { 27 })..30 {
                for x in 0..6 {
                    if connected || y == 29 || (selected && (x == 0 || x == 5 || y == 25)) {
                        self.0[y * STRIDE + i as usize + 1] &= !(0x40 >> x);
                    }
                }
            }
        }
        // ZMK hides missing/zero batteries. Both rows share a left edge.
        let icon = |level: Option<u8>, charging: bool| {
            level
                .filter(|v| (1..=100).contains(v))
                .map(|v| usize::from(charging) * 100 + v as usize - 1)
        };
        let rows = [
            icon(s.battery, s.usb),
            icon(
                s.right_battery.filter(|_| s.right_connected),
                s.right_charging,
            ),
        ];
        let widths = include_bytes!("u3b/widths.bin");
        let widest = rows.iter().flatten().map(|&i| widths[i]).max().unwrap_or(0);
        for (row, i) in rows.into_iter().flatten().enumerate() {
            self.tile(
                &battery_tiles::unpack(i),
                0,
                (64, 14),
                88 + i32::from(widths[i]) - i32::from(widest),
                14 * row as i32,
            );
        }
        self.tile(
            include_bytes!("u3b/center.bin"),
            usize::from(s.right_connected),
            (152, 82),
            0,
            32,
        );
        if (7..=9).contains(&s.layer) {
            use embedded_graphics::{mono_font::{ascii::FONT_10X20, MonoTextStyle}, text::Text};
            let label = ["L7", "L8", "L9"][(s.layer - 7) as usize];
            Text::new(label, Point::new(4, 146), MonoTextStyle::new(&FONT_10X20, BinaryColor::Off))
                .draw(self).unwrap();
        } else {
            self.tile(include_bytes!("u3b/layers.bin"), s.layer.min(5) as usize, (64, 23), 0, 129);
        }
        let mods = (s.mods | (s.mods >> 4)) & 15;
        self.tile(
            include_bytes!("u3b/keys.bin"),
            mods as usize + 16 * usize::from(s.caps),
            (88, 23),
            64,
            129,
        );
    }
}
