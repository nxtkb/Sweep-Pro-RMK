// Temporary overlay only. Keep the book selection and the desktop status intact.
use crate::render::{Frame, STRIDE, VisualState};
use embedded_graphics::{
    mono_font::{
        MonoTextStyle,
        ascii::{FONT_7X13_BOLD, FONT_8X13_BOLD, FONT_9X15_BOLD},
    },
    pixelcolor::BinaryColor::{Off as BLACK, On as WHITE},
    prelude::*,
    primitives::{Circle, PrimitiveStyle, Rectangle, RoundedRectangle},
    text::{Alignment, Text},
};

#[derive(Default)]
pub struct Notice {
    last: Option<(u8, u8, u32)>,
    until: u64,
}

impl Notice {
    pub fn draw(
        &mut self,
        frame: &mut Frame,
        state: VisualState,
        now: u64,
        event: Option<(u8, u8, [u8; 24], u32)>,
    ) -> Option<u64> {
        let Some((selected, bound, name, sequence)) = event else {
            self.last = None;
            return None;
        };
        if state.ble_profile != selected
            || state.ble_connected
            || selected >= 5
            || bound >= 5
            || selected == bound
        {
            return None;
        }
        let id = (selected, bound, sequence);
        if self.last != Some(id) {
            // Consume another attempt during the overlay without extending it.
            if now >= self.until || self.last.map(|(a, b, _)| (a, b)) != Some((selected, bound)) {
                self.until = now + 5000;
            }
            self.last = Some(id);
        }
        if now >= self.until {
            return None;
        }

        frame.render(state);
        frame.0[30 * STRIDE..129 * STRIDE].fill(255);
        let rect = |x, y, w, h| Rectangle::new(Point::new(x, y), Size::new(w, h));
        let fill = |c| PrimitiveStyle::with_fill(c);
        let rounded = |r, n| RoundedRectangle::with_equal_corners(r, Size::new(n, n));
        let text = |frame: &mut Frame, s: &str, x, y, font, color| {
            Text::with_alignment(
                s,
                Point::new(x, y),
                MonoTextStyle::new(font, color),
                Alignment::Center,
            )
            .draw(frame)
            .unwrap();
        };
        let mut waiting = *b"BT1  Waiting...";
        waiting[2] += selected;
        text(
            frame,
            core::str::from_utf8(&waiting).unwrap(),
            76,
            40,
            &FONT_7X13_BOLD,
            BLACK,
        );
        rounded(rect(8, 46, 136, 81), 6)
            .into_styled(PrimitiveStyle::with_stroke(BLACK, 1))
            .draw(frame)
            .unwrap();
        let name = core::str::from_utf8(&name)
            .unwrap_or("")
            .trim_end_matches('\0')
            .trim();
        let named = !name.is_empty() && name.bytes().all(|b| (32..127).contains(&b));
        let y = if named { 51 } else { 58 };
        for r in [
            rect(62, y, 23, 16),
            rect(72, y + 16, 3, 3),
            rect(67, y + 19, 13, 2),
        ] {
            r.into_styled(fill(BLACK)).draw(frame).unwrap();
        }
        rect(64, y + 2, 19, 12)
            .into_styled(fill(WHITE))
            .draw(frame)
            .unwrap();
        for (size, color) in [(19, WHITE), (15, BLACK)] {
            Circle::with_center(Point::new(84, y + 14), size)
                .into_styled(fill(color))
                .draw(frame)
                .unwrap();
        }
        for r in [rect(83, y + 9, 3, 6), rect(83, y + 17, 3, 2)] {
            r.into_styled(fill(WHITE)).draw(frame).unwrap();
        }
        if named {
            let mut short = [b'.'; 15];
            let label = if name.len() > 15 {
                short[..12].copy_from_slice(&name.as_bytes()[..12]);
                core::str::from_utf8(&short).unwrap()
            } else {
                name
            };
            text(frame, label, 76, 85, &FONT_8X13_BOLD, BLACK);
        }
        let shift = if named { 0 } else { 7 };
        text(
            frame,
            "Already paired",
            76,
            100 - shift,
            &FONT_8X13_BOLD,
            BLACK,
        );
        rounded(rect(53, 104 - shift, 46, 18), 4)
            .into_styled(fill(BLACK))
            .draw(frame)
            .unwrap();
        text(
            frame,
            ["BT1", "BT2", "BT3", "BT4", "BT5"][bound as usize],
            76,
            117 - shift,
            &FONT_9X15_BOLD,
            WHITE,
        );
        Some(self.until)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::FRAME_SIZE;
    #[test]
    fn names_are_optional_and_slots_are_dynamic() {
        let render = |slot, name| {
            let mut f = Frame([255; FRAME_SIZE]);
            let state = VisualState {
                ble_profile: 4,
                ..Default::default()
            };
            Notice::default()
                .draw(&mut f, state, 0, Some((4, slot, name, 1)))
                .unwrap();
            f.0
        };
        assert_eq!(render(0, [0; 24]), render(0, [255; 24]));
        assert_ne!(render(0, [0; 24]), render(1, [0; 24]));
        assert_eq!(
            render(0, [b'a'; 24]),
            render(0, *b"aaaaaaaaaaaa...         ")
        );
    }

    #[test]
    fn repeated_failures_do_not_extend_notice() {
        let mut n = Notice::default();
        let mut f = Frame([255; FRAME_SIZE]);
        let s = VisualState {
            ble_profile: 2,
            online: 1,
            battery: Some(100),
            right_connected: true,
            ..Default::default()
        };
        let mut name = [0; 24];
        name[..8].copy_from_slice(b"Mac Mini");
        let event = Some((2, 0, name, 1));
        f.render(s);
        let home = f.0;
        assert_eq!(n.draw(&mut f, s, 100, event), Some(5100));
        assert_eq!(f.0[..30 * STRIDE], home[..30 * STRIDE]);
        assert_eq!(f.0[129 * STRIDE..], home[129 * STRIDE..]);
        assert_ne!(f.0, home);
        assert_eq!(n.draw(&mut f, s, 5099, event), Some(5100));
        let event = Some((2, 0, name, 2));
        assert_eq!(n.draw(&mut f, s, 5099, event), Some(5100));
        assert_eq!(n.draw(&mut f, s, 5100, event), None);
        assert_eq!(n.draw(&mut f, s, 9000, event), None);
        let event = Some((2, 0, name, 3));
        assert_eq!(n.draw(&mut f, s, 9001, event), Some(14001));
        assert_eq!(n.draw(&mut f, s, 9010, None), None);
        assert_eq!(n.draw(&mut f, s, 9020, event), Some(14020));
        for next in [
            VisualState {
                ble_connected: true,
                ..s
            },
            VisualState {
                ble_profile: 0,
                ..s
            },
        ] {
            assert_eq!(n.draw(&mut f, next, 9030, event), None);
        }
    }
}
