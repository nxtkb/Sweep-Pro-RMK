pub const FRAME: usize = 152 * 19;
pub const PAGE: usize = FRAME + 16;
pub const MAX: usize = 4 + PAGE * 6;
const TILES: [(usize, usize, usize, usize); 6] = [
    (0, 0, 48, 24),
    (88, 0, 64, 28),
    (0, 32, 152, 82),
    (0, 116, 152, 12),
    (0, 129, 64, 23),
    (64, 129, 88, 23),
];

pub fn valid(data: &[u8]) -> bool {
    data.len() >= 4
        && (1..=6).contains(&data[0])
        && data[1] < data[0]
        && data.len() == 4 + data[0] as usize * PAGE
        && data[4..].chunks_exact(PAGE).all(|page| {
            page[0] == 0
                || (page[0] == 1
                    && page[1] < 64
                    && page[2] < 2
                    && TILES
                        .iter()
                        .enumerate()
                        .all(|(index, &(_, _, width, height))| {
                            page[4 + 2 * index] as usize + width <= 152
                                && page[5 + 2 * index] as usize + height <= 152
                        }))
        })
}

pub fn crc(data: &[u8]) -> u32 {
    let mut value = !0u32;
    for byte in data {
        value ^= u32::from(*byte);
        for _ in 0..8 {
            value = (value >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(value & 1));
        }
    }
    !value
}

pub struct Book {
    pub bytes: [u8; MAX],
    current: usize,
}
impl Book {
    pub const fn new() -> Self {
        Self {
            bytes: [0; MAX],
            current: 0,
        }
    }
    pub fn load(&mut self, data: &[u8]) {
        self.bytes[..data.len()].copy_from_slice(data);
        self.current = data[1] as usize;
    }
    pub fn advance(&mut self) -> bool {
        if self.bytes[0] < 2 {
            return false;
        }
        self.current = (self.current + 1) % self.bytes[0] as usize;
        true
    }
    pub fn draw(&self, out: &mut [u8; FRAME], render: impl FnOnce(&mut [u8; FRAME])) {
        if self.bytes[0] == 0 {
            return render(out);
        }
        let start = 4 + PAGE * self.current;
        let page = &self.bytes[start..start + PAGE];
        if page[0] == 0 {
            out.copy_from_slice(&page[16..]);
            return;
        }
        let mut source = [255; FRAME];
        render(&mut source);
        out.fill(255);
        for (index, (left, top, width, height)) in TILES.into_iter().enumerate() {
            if page[1] & (1 << index) == 0 {
                continue;
            }
            let x0 = page[4 + 2 * index] as usize;
            let y0 = page[5 + 2 * index] as usize;
            for row in 0..height {
                for col in 0..width {
                    if source[(top + row) * 19 + (left + col) / 8] & (128 >> (col % 8)) == 0 {
                        out[(y0 + row) * 19 + (x0 + col) / 8] &= !(128 >> ((x0 + col) % 8));
                    }
                }
            }
        }
        if page[2] != 0 {
            for byte in out {
                *byte = !*byte;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pages() {
        assert_eq!(crc(b"123456789"), 0xcbf43926);
        let mut data = [0; 4 + 2 * PAGE];
        data[..2].copy_from_slice(&[2, 1]);
        data[4..6].copy_from_slice(&[1, 1]);
        data[8] = 3;
        assert!(valid(&data));
        let mut book = Book::new();
        book.load(&data);
        let mut out = [255; FRAME];
        book.draw(&mut out, |_| panic!());
        assert_eq!(out, [0; FRAME]);
        assert!(book.advance());
        book.draw(&mut out, |pixels| pixels[0] = 127);
        assert_eq!(out[0], 239);
        data[8] = 105;
        assert!(!valid(&data));
        assert!(!valid(&data[1..]));
        assert!(!valid(&[]));
    }
}
