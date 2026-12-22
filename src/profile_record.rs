use super::{
    crc,
    gesture_profiles::{self, Profiles},
};

pub const PACKET: usize = 150;
pub const RECORD: usize = 184;
pub const EXT: &[u8; 4] = b"GP01";

pub fn pack(flags: u8, c: [u8; 48], p: Profiles) -> [u8; PACKET] {
    let mut b = [0; PACKET];
    b[..4].copy_from_slice(b"TPG1");
    b[4] = flags;
    b[5] = 138;
    b[8..56].copy_from_slice(&c);
    b[56..146].copy_from_slice(p.as_flattened());
    let sum = crc(&b[..146]);
    b[146..].copy_from_slice(&sum.to_le_bytes());
    b
}
fn tables(data: &[u8]) -> Option<Profiles> {
    let mut p = [[0; 30]; 3];
    p.as_flattened_mut().copy_from_slice(data);
    p.iter().all(|t| gesture_profiles::valid(t)).then_some(p)
}
pub fn unpack(b: &[u8]) -> Option<([u8; 48], Profiles)> {
    if b.len() != PACKET || &b[..8] != b"TPG1\0\x8a\0\0" || b[146..] != crc(&b[..146]).to_le_bytes()
    {
        return None;
    }
    Some((b[8..56].try_into().ok()?, tables(&b[56..146])?))
}
// Keep the old header and the first OS entry readable by earlier firmware.
// Only the profile extension is covered here; the route journal has its own checksums.
pub fn seal(b: &mut [u8; RECORD], p: Profiles) {
    b[76..80].copy_from_slice(EXT);
    b[88..178].copy_from_slice(p.as_flattened());
    let sum = crc(&b[88..180]);
    b[180..].copy_from_slice(&sum.to_le_bytes());
}
pub fn load(b: &[u8; RECORD], c: &[u8; 48]) -> Option<Profiles> {
    if b[76..80] == [255; 4] {
        return Some(gesture_profiles::migrate(c));
    }
    if &b[76..80] != EXT || b[180..] != crc(&b[88..180]).to_le_bytes() {
        return None;
    }
    tables(&b[88..178])
}
#[test]
fn migration_wire_and_flash() {
    let mut flash = [255; RECORD];
    let mut c = [0; 48];
    c[16] = 2;
    let mut p = load(&flash, &c).unwrap();
    assert!(p.iter().all(|t| t[0] == 2));
    p[1][0] = 5;
    p[2][0] = 7;
    let mut wire = pack(0, c, p);
    assert_eq!(unpack(&wire), Some((c, p)));
    wire[78] ^= 1;
    assert!(unpack(&wire).is_none());
    assert!(unpack(&wire[..60]).is_none());
    seal(&mut flash, p);
    assert_eq!(load(&flash, &c), Some(p));
    flash[100] ^= 1;
    assert!(load(&flash, &c).is_none());
    p[2][0] = 255;
    assert!(unpack(&pack(0, c, p)).is_none());
}
