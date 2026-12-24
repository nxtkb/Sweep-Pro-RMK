// Extract only the original outline and glyph masks at compile time.
// Black pixels are set while composing a row, then inverted for the panel.
const fn mask(index: usize, shift: usize, bits: u32, y: usize) -> u32 {
    let original = include_bytes!("u3b/battery.bin");
    let mut row = 0u64;
    let mut x = 0;
    while x < 8 {
        row = (row << 8) | !original[index * 112 + y * 8 + x] as u64;
        x += 1;
    }
    (row >> shift) as u32 & bits
}

static OUTLINE: [u32; 14] = {
    let mut rows = [0; 14];
    let mut y = 0;
    while y < 14 {
        rows[y] = mask(0, 37 - 19, 0x7ffff, y);
        if y >= 4 && y < 10 {
            rows[y] &= !(1 << 16); // remove the 1% fill
        }
        y += 1;
    }
    rows
};

static GLYPHS: [[u8; 12]; 14] = {
    let mut rows = [[0; 12]; 14];
    let mut y = 0;
    while y < 14 {
        let mut d = 0;
        while d < 10 {
            rows[y][d] = mask((d + 9) % 10, 11, 31, y) as u8;
            d += 1;
        }
        rows[y][10] = mask(0, 2, 127, y) as u8; // %
        rows[y][11] = mask(100, 2, 127, y) as u8; // lightning
        y += 1;
    }
    rows
};

pub fn width(index: usize) -> u8 {
    let value = index % 100 + 1;
    37 + 7 * (value >= 10) as u8 + 7 * (value == 100) as u8 + 11 * (index >= 100) as u8
}

pub fn unpack(index: usize) -> [u8; 112] {
    let width = width(index) as usize;
    let value = index % 100 + 1;
    let bars = ((13 * value + 50) / 100).max(1);
    let fill = ((1u64 << bars) - 1) << (width - 2 - bars);
    let percent = if index >= 100 { 13 } else { 2 };
    let mut tile = [0; 112];
    for (y, row) in tile.chunks_exact_mut(8).enumerate() {
        let glyph = &GLYPHS[y];
        let mut ink = (OUTLINE[y] as u64) << (width - 19);
        if (4..10).contains(&y) {
            ink |= fill;
        }
        ink |= (glyph[10] as u64) << percent;
        if index >= 100 {
            ink |= (glyph[11] as u64) << 2;
        }
        let mut n = value;
        let mut shift = percent + 9;
        while n > 0 {
            ink |= (glyph[n % 10] as u64) << shift;
            shift += 7;
            n /= 10;
        }
        row.copy_from_slice(&(!ink).to_be_bytes());
    }
    tile
}
#[test]
fn all_battery_levels_and_charging_states_match() {
    let original = include_bytes!("u3b/battery.bin");
    for index in 0..200 {
        assert_eq!(width(index), include_bytes!("u3b/widths.bin")[index]);
        assert_eq!(unpack(index), original[112 * index..112 * index + 112]);
    }
}
