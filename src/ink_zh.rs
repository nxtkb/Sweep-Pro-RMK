// Packed in Flash, MSB first. See fonts/Unifont-OFL.txt and fonts/zh.txt.
const FONT: &[u8; 300 * 34] = include_bytes!("fonts/zh.bin");
const LAYERS: [&str; 6] = ["默认层", "视窗层", "数字层", "符号层", "功能层", "鼠标层"];
const LINKS: [&str; 2] = ["右手未连接", "右手已连接"];

fn glyph(c: char) -> Option<&'static [u8]> {
    let rows = FONT.as_chunks::<34>().0;
    let index = rows
        .binary_search_by_key(&(c as u32), |g| u16::from_be_bytes([g[0], g[1]]) as u32)
        .ok()?;
    Some(&rows[index][2..])
}

// Replace only the text strips before widget movement, masking and inversion.
// Labels start on a half-byte or byte boundary; white pixels are 1.
fn label(frame: &mut [u8; 152 * 19], text: &str, x: usize, y: usize) {
    for (n, c) in text.chars().enumerate() {
        let Some(bits) = glyph(c) else { continue };
        let x = x + 16 * n;
        for (row, bytes) in bits.chunks_exact(2).enumerate() {
            let start = (y + row) * 19 + x / 8;
            let line =
                (u32::from(u16::from_be_bytes([bytes[0], bytes[1]])) << (8 - x % 8)).to_be_bytes();
            for k in 0..3 {
                frame[start + k] &= !line[k + 1];
            }
        }
    }
}

pub fn localize(frame: &mut [u8; 152 * 19], right_connected: bool, layer: u8) {
    frame[94 * 19..114 * 19].fill(255);
    label(frame, LINKS[usize::from(right_connected)], 36, 96);
    for row in 129..152 {
        frame[row * 19..row * 19 + 8].fill(255);
    }
    label(
        frame,
        LAYERS.get(layer as usize).unwrap_or(&LAYERS[0]),
        4,
        133,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn complete_sorted_font() {
        let mut previous = 0;
        for entry in FONT.chunks_exact(34) {
            let code = u16::from_be_bytes([entry[0], entry[1]]);
            assert!(code > previous);
            previous = code;
        }
        for c in include_str!("fonts/zh.txt")
            .chars()
            .filter(|c| !c.is_whitespace())
            .chain(LAYERS.into_iter().chain(LINKS).flat_map(str::chars))
        {
            assert!(glyph(c).unwrap().iter().any(|b| *b != 0));
        }
        assert!(glyph('🦀').is_none());
    }

    #[test]
    fn strips_follow_the_link_and_layer_only() {
        let mut a = [0; 152 * 19];
        localize(&mut a, false, 0);
        for layer in 0..6 {
            let mut b = [0; 152 * 19];
            localize(&mut b, true, layer);
            assert_ne!(&a[94 * 19..114 * 19], &b[94 * 19..114 * 19]);
            assert_eq!(a[129 * 19..] == b[129 * 19..], layer == 0);
            for (i, &byte) in b.iter().enumerate() {
                if !(94..114).contains(&(i / 19)) && (i / 19 < 129 || i % 19 >= 8) {
                    assert_eq!(byte, 0);
                }
            }
        }
    }
}
