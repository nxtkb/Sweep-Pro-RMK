// NXTKB AI Monitor. Only volatile frames matching a USB-provisioned page are accepted.
// Request: empty = read settings, otherwise CRC32 LE | offset LE | up to 224 bytes.
// Reply: current settings, or the verified CRC32 on the final chunk.
use crate::ink_book::{Book, FRAME, crc};

pub struct Receiver {
    bytes: [u8; FRAME + 4],
    next: usize,
    checksum: u32,
}

impl Receiver {
    pub const fn new() -> Self {
        Self {
            bytes: [0; FRAME + 4],
            next: 0,
            checksum: 0,
        }
    }

    pub fn accept(&mut self, book: &mut Book, packet: &[u8]) -> Option<([u8; 4], bool)> {
        let settings = book.settings();
        if packet.is_empty() {
            return Some((settings, false));
        }
        if settings[0] == 0 || !(7..=230).contains(&packet.len()) {
            return None;
        }
        let checksum = u32::from_le_bytes(packet[..4].try_into().ok()?);
        let offset = u16::from_le_bytes([packet[4], packet[5]]) as usize;
        let data = &packet[6..];
        if offset == 0 {
            self.next = 0;
            self.checksum = checksum;
            if !data.starts_with(&settings) {
                return None;
            }
        }
        if self.next != offset || self.checksum != checksum {
            return None;
        }
        let end = offset + data.len();
        self.bytes.get_mut(offset..end)?.copy_from_slice(data);
        self.next = end;
        if end < self.bytes.len() {
            return Some((settings, false));
        }
        self.next = 0;
        if crc(&self.bytes) != checksum || !book.update(&self.bytes) {
            return None;
        }
        Some((checksum.to_le_bytes(), true))
    }
}
