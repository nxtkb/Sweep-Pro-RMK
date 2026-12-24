pub const FRAME: usize = 152 * 19;
pub const PAGE: usize = FRAME + 16;
pub const MAX: usize = 4 + PAGE * 10;
type Tile = (usize, usize, usize, usize);
const TILES: [Tile; 6] = [
    (0, 0, 48, 24),
    (88, 0, 64, 28),
    (0, 32, 152, 82),
    (0, 116, 152, 12),
    (0, 129, 64, 23),
    (64, 129, 88, 23),
];

// INK1 type 3 uses the first four unused status payload bytes for positions 7–8.
// Source bounds include both states of the split link. Match desktop inkPages.ts.
const HOME: [Tile; 8] = [
    TILES[0], TILES[1],
    (23, 34, 104, 30), // NXTKB
    (50, 71, 52, 11),  // live split link
    (37, 99, 78, 13),  // model
    TILES[3], TILES[4], TILES[5],
];

fn valid_layout(page: &[u8], tiles: &[Tile]) -> bool {
    page[2] < 2 && tiles.iter().enumerate().all(|(i, &(_, _, w, h))| {
        page[4 + 2*i] as usize + w <= 152 && page[5 + 2*i] as usize + h <= 152
    })
}

pub fn valid(data: &[u8]) -> bool {
    data.len() >= 4
        && (1..=10).contains(&data[0])
        && data[1] < data[0]
        && data[4..].chunks_exact(PAGE).filter(|p| p[0] == 6).count() <= 1
        && data.len() == 4 + data[0] as usize * PAGE
        && data[4..].chunks_exact(PAGE).filter(|p| p[0] == 2).count() <= 1
        && data[4..].chunks_exact(PAGE).filter(|p| p[0] == 4).count() <= 1
        && data[4..].chunks_exact(PAGE).filter(|p| p[0] == 5).count() <= 1
        && (data[2..4] == [0, 0]
            || ((1..=4).contains(&data[2])
                && (1..=10).contains(&data[3])
                && data[4..]
                    .chunks_exact(PAGE)
                    .filter(|page| page[3] == 0xa1)
                    .count()
                    == 1
                && data[4..]
                    .chunks_exact(PAGE)
                    .any(|page| page[3] == 0xa1 && page[0] == 0 && page[1] <= 1)))
        && data[4..].chunks_exact(PAGE).all(|page| {
            page[0] == 0
                || (matches!(page[0], 4 | 5) && page[1] == 1 && page[2] < 3 && page[3..16] == [0; 13])
                || (matches!(page[0], 2 | 6) && page[1] == 1 && page[2..16] == [0; 14])
                || (page[0] == 1 && page[1] < 64 && page[3] <= 1 && valid_layout(page, &TILES))
                || (page[0] == 3 && page[3] == 0 && valid_layout(page, &HOME))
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
    pub live: bool,
    current: usize,
}
impl Book {
    pub const fn new() -> Self {
        Self {
            bytes: [0; MAX],
            live: false,
            current: 0,
        }
    }
    pub fn load(&mut self, data: &[u8]) {
        self.live = false;
        self.bytes[..data.len()].copy_from_slice(data);
        self.current = data[1] as usize;
    }
    pub fn links(&self) -> bool {
        self.bytes[0] != 0 && self.bytes[4 + PAGE * self.current] == 6
    }
    pub fn trackpad_template(&self) -> Option<(u8, &[u8])> {
        let start = 4 + PAGE * self.current;
        (self.bytes[0] != 0 && self.bytes[start] == 5)
            .then(|| (self.bytes[start + 2], &self.bytes[start + 16..start + PAGE]))
    }
    pub fn typing_template(&self) -> Option<(u8, &[u8])> {
        let start = 4 + PAGE * self.current;
        (self.bytes[0] != 0 && self.bytes[start] == 4)
            .then(|| (self.bytes[start + 2], &self.bytes[start + 16..start + PAGE]))
    }
    pub fn clock_template(&self) -> Option<&[u8]> {
        let start = 4 + PAGE * self.current;
        (self.bytes[0] != 0 && self.bytes[start] == 2)
            .then(|| &self.bytes[start + 16..start + PAGE])
    }
    fn monitor(&self) -> Option<usize> {
        if self.bytes[2] == 0 {
            return None;
        }
        (0..self.bytes[0] as usize).find(|index| self.bytes[7 + index * PAGE] == 0xa1)
    }
    pub fn settings(&self) -> [u8; 4] {
        self.monitor().map_or([0; 4], |index| {
            [
                self.bytes[2],
                self.bytes[3],
                self.bytes[5 + PAGE * index],
                0,
            ]
        })
    }
    pub fn update(&mut self, data: &[u8]) -> bool {
        let Some(index) = self.monitor() else {
            return false;
        };
        if data.len() != FRAME + 4 || data[..4] != self.settings() {
            return false;
        }
        let start = 20 + PAGE * index;
        self.bytes[start..start + FRAME].copy_from_slice(&data[4..]);
        self.live = true;
        true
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
        let tiles: &[Tile] = if page[0] == 3 { &HOME } else { &TILES };
        for (index, &(left, top, width, height)) in tiles.iter().enumerate() {
            if page[1] & (1 << index) == 0 {
                continue;
            }
            let x0 = page[4 + 2 * index] as usize;
            let y0 = page[5 + 2 * index] as usize;
            for row in 0..height {
                for col in 0..width {
                    if source[(top + row) * 19 + (left + col) / 8] & (128 >> ((left + col) % 8)) == 0 {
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
    fn pad_layout_version_bounds_and_uniqueness() {
        let mut data = [0; 4 + 2*PAGE];
        data[..2].copy_from_slice(&[2,1]);
        data[4+PAGE..7+PAGE].copy_from_slice(&[5,1,2]);
        assert!(valid(&data));
        let mut book = Book::new();
        book.load(&data);
        assert_eq!(book.trackpad_template().unwrap().0,2);
        assert!(book.advance());
        assert!(book.trackpad_template().is_none());
        for header in [[5,0,2,0], [5,1,3,0], [5,1,0,1]] {
            data[4+PAGE..8+PAGE].copy_from_slice(&header);
            assert!(!valid(&data));
        }
        data[4+PAGE..8+PAGE].copy_from_slice(&[5,1,0,0]);
        data[4..6].copy_from_slice(&[5,1]);
        assert!(!valid(&data));
    }
    #[test]
    fn five_pages_with_live_typing_and_ai() {
        let mut data = [0; 4 + 5 * PAGE];
        data[..4].copy_from_slice(&[5, 1, 2, 2]);
        data[7 + PAGE] = 0xa1;
        data[4 + PAGE*2..7 + PAGE*2].copy_from_slice(&[4,1,2]);
        data[4 + PAGE*3..6 + PAGE*3].copy_from_slice(&[2,1]);
        assert!(valid(&data));
        let mut book = Book::new();
        book.load(&data);
        assert!(book.advance());
        let mut update = [255; FRAME + 4];
        update[..4].copy_from_slice(&book.settings());
        assert!(book.update(&update));
        assert_eq!(book.typing_template().unwrap(), (2, &[0; FRAME][..]));
        assert!(book.advance());
        assert!(book.clock_template().is_some());
        assert!(book.typing_template().is_none());
        data[6 + PAGE*2] = 3;
        assert!(!valid(&data));
        data[6 + PAGE*2] = 0;
        data[4..6].copy_from_slice(&[4,1]);
        assert!(!valid(&data));
    }
    #[test]
    fn clock_and_monitor_have_independent_pages() {
        let mut data = [0; 4 + 2 * PAGE];
        data[..6].copy_from_slice(&[2, 0, 2, 3, 2, 1]);
        data[7 + PAGE] = 0xa1;
        assert!(valid(&data));
        let mut book = Book::new();
        book.load(&data);
        let mut update = [255; FRAME + 4];
        update[..4].copy_from_slice(&book.settings());
        assert!(book.update(&update));
        assert_eq!(book.clock_template().unwrap(), &[0; FRAME]);
        assert!(book.advance());
        assert!(book.clock_template().is_none());
        data[5] = 2;
        assert!(!valid(&data));
        data[2..4].fill(0);
        data[5] = 1;
        data[4+PAGE..8+PAGE].copy_from_slice(&[2,1,0,0]);
        assert!(!valid(&data));
    }
    #[test]
    fn monitor_is_bound_to_saved_source() {
        let mut data = [0; 4 + 2 * PAGE];
        data[..4].copy_from_slice(&[2, 1, 3, 2]);
        assert!(!valid(&data));
        data[7 + PAGE] = 0xa1;
        assert!(valid(&data));
        let mut book = Book::new();
        book.load(&data);
        let mut update = [255; FRAME + 4];
        update[..4].copy_from_slice(&[2, 2, 0, 0]);
        assert!(!book.update(&update));
        update[0] = 3;
        assert!(book.update(&update));
        let mut frame = [0; FRAME];
        book.draw(&mut frame, |_| panic!());
        assert_eq!(frame, [255; FRAME]);
        book.load(&data);
        assert_eq!(book.settings(), [3, 2, 0, 0]);
        assert!(!book.live);
        book.draw(&mut frame, |_| panic!());
        assert_eq!(frame, [0; FRAME]);
    }
    #[test]
    fn independent_home_tiles() {
        let mut data = [0; 4 + PAGE];
        data[0] = 1;
        data[4] = 3;
        let mut book = Book::new();
        for (i, &(_, _, w, h)) in HOME.iter().enumerate() {
            data[8 + 2*i] = (152-w) as u8;
            data[9 + 2*i] = (152-h) as u8;
            assert!(valid(&data));
            for axis in 0..2 {
                data[8 + 2*i + axis] += 1;
                assert!(!valid(&data));
                data[8 + 2*i + axis] -= 1;
            }
            data[8 + 2*i..10 + 2*i].fill(0);
        }
        // One black pixel in the top left of each of the three exact source rectangles.
        for mask in 0..8 {
            data[5] = mask << 2;
            data[12..18].copy_from_slice(&[1, 0, 3, 50, 5, 100]);
            book.load(&data);
            let mut out = [0; FRAME];
            book.draw(&mut out, |source| {
                for &(x,y,_,_) in &HOME[2..5] {
                    source[y*19 + x/8] &= !(128 >> (x%8));
                }
            });
            let mut expected = [255; FRAME];
            for (bit, (x,y)) in [(1,0), (3,50), (5,100)].into_iter().enumerate() {
                if mask & (1<<bit) != 0 { expected[y*19] &= !(128 >> x); }
            }
            assert_eq!(out, expected);
        }
        data[4..8].copy_from_slice(&[1, 4, 0, 1]);
        data[8..24].fill(0);
        assert!(valid(&data)); // old Chinese preference now renders in English
    }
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

#[test]
fn links_at_ten_and_legacy_books() {
    let mut data = [0u8; MAX];
    for n in 1..=10 {
        data[0]=n;
        data[1]=n-1;
        assert!(valid(&data[..4+n as usize*PAGE]));
    }
    let last=4+9*PAGE;
    data[last..last+2].copy_from_slice(&[6,1]);
    let mut book=Book::new();
    assert!(valid(&data));
    book.load(&data);
    assert!(book.links());
    assert!(book.advance() && !book.links());
    data[4..6].copy_from_slice(&[6,1]);
    assert!(!valid(&data));
    data[4..6].fill(0);
    data[0]=11;
    assert!(!valid(&data));
}

// Relative to 0xd0000. The old second bank starts at 0x6000 and
// overlaps the extended first bank. Always migrate to HIGH first.
pub const HIGH: u32 = 0xe000;
pub const LEGACY: u32 = 0x6000;
pub const NAMES: u32 = 0x16000;
const _: () = assert!(MAX + 20 <= 0x8000 && HIGH + 0x8000 == NAMES);

pub fn next_bank(previous: u32) -> u32 {
    if previous == HIGH { 0 } else { HIGH }
}

pub fn encode_names(generation: u32, rows: [[u8;30];5]) -> [u8;164] {
    let mut record = [0;164];
    record[..4].copy_from_slice(b"BLN1");
    record[4..8].copy_from_slice(&generation.to_le_bytes());
    for (dest,row) in record[8..158].chunks_exact_mut(30).zip(rows) {
        dest.copy_from_slice(&row);
    }
    let check=crc(&record[..160]);
    record[160..].copy_from_slice(&check.to_le_bytes());
    record
}

pub fn decode_names(record: &[u8;164]) -> Option<(u32,[[u8;30];5])> {
    if &record[..4] != b"BLN1" || crc(&record[..160]).to_le_bytes() != record[160..] {return None}
    let generation = u32::from_le_bytes(record[4..8].try_into().ok()?);
    let mut rows=[[0;30];5];
    for (row,src) in rows.iter_mut().zip(record[8..158].chunks_exact(30)) {
        row.copy_from_slice(src);
    }
    Some((generation,rows))
}

#[test]
fn migrate_without_touching_live_bank_pad_or_bonds() {
    for previous in [0,LEGACY,HIGH] {
        let base=next_bank(previous);
        assert!(base+0x8000<=previous || base>=previous+0x8000);
        assert!(base+0x8000<=0xc000 || base>=0xe000);
        assert!(base+0x8000<=NAMES);
    }
    assert_eq!(0xd0000+NAMES+8192,0xe8000);
}

#[test]
fn remembered_names_survive_restart_and_reject_corruption() {
    let mut rows=[[0u8;30];5];
    rows[2][6..14].copy_from_slice(b"Mac Mini");
    let mut record=encode_names(12,rows);
    assert_eq!(decode_names(&record),Some((12,rows)));
    record[75]^=1;
    assert!(decode_names(&record).is_none());
    rows[2].fill(0);
    assert_eq!(decode_names(&encode_names(13,rows)),Some((13,[[0;30];5])));
}
