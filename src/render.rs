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
    // Byte-aligned sheets share identical scanlines across all states.
    fn tile(
        &mut self,
        sheet: &[u8],
        idx: usize,
        (stride, height, count): (usize, usize, usize),
        x_byte: usize,
        y: usize,
    ) {
        let (indices, rows) = sheet.split_at(height * count);
        for row in 0..height {
            let dest = (y + row) * STRIDE + x_byte;
            let start = indices[idx * height + row] as usize * stride;
            self.0[dest..dest + stride].copy_from_slice(&rows[start..start + stride]);
        }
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
            include_bytes!("u3b/output.rows"),
            (source * 3 + link) * 5 + s.ble_profile.min(4) as usize,
            (6, 24, 45),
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
        let widest = rows
            .iter()
            .flatten()
            .map(|&i| battery_tiles::width(i))
            .max()
            .unwrap_or(0);
        for (row, i) in rows.into_iter().flatten().enumerate() {
            let tile = battery_tiles::unpack(i);
            let raw = ImageRaw::<BinaryColor>::new(&tile, 64);
            let x = 88 + i32::from(battery_tiles::width(i)) - i32::from(widest);
            Image::new(&raw, Point::new(x, 14 * row as i32))
                .draw(self)
                .unwrap();
        }
        self.tile(
            include_bytes!("u3b/center.rows"),
            usize::from(s.right_connected),
            (19, 82, 2),
            0,
            32,
        );
        if (7..=9).contains(&s.layer) {
            use embedded_graphics::{
                mono_font::{MonoTextStyle, ascii::FONT_10X20},
                text::Text,
            };
            let label = ["L7", "L8", "L9"][(s.layer - 7) as usize];
            Text::new(
                label,
                Point::new(4, 146),
                MonoTextStyle::new(&FONT_10X20, BinaryColor::Off),
            )
            .draw(self)
            .unwrap();
        } else {
            self.tile(
                include_bytes!("u3b/layers.rows"),
                s.layer.min(5) as usize,
                (8, 23, 6),
                0,
                129,
            );
        }
        let mods = (s.mods | (s.mods >> 4)) & 15;
        self.tile(
            include_bytes!("u3b/keys.rows"),
            mods as usize + 16 * usize::from(s.caps),
            (11, 23, 32),
            8,
            129,
        );
    }
}

#[test]
fn all_shared_scanlines_match_original_sheets() {
    macro_rules! check {
        ($name:literal, $stride:expr, $height:expr, $count:expr) => {{
            let raw = include_bytes!(concat!("u3b/", $name, ".bin"));
            let packed = include_bytes!(concat!("u3b/", $name, ".rows"));
            for (i, tile) in raw.chunks_exact($stride * $height).enumerate() {
                let mut frame = Frame([0; FRAME_SIZE]);
                frame.tile(packed, i, ($stride, $height, $count), 0, 0);
                for (y, row) in tile.chunks_exact($stride).enumerate() {
                    assert_eq!(&frame.0[y * STRIDE..y * STRIDE + $stride], row);
                }
            }
        }};
    }
    check!("output", 6, 24, 45);
    check!("center", 19, 82, 2);
    check!("layers", 8, 23, 6);
    check!("keys", 11, 23, 32);
}
