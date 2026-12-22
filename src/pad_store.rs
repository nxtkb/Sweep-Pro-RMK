use embassy_embedded_hal::flash::partition::Partition;
use embassy_sync::mutex::Mutex;
use embassy_usb::control::{InResponse, OutResponse, Recipient, Request, RequestType};
use embedded_storage_async::nor_flash::{NorFlash, ReadNorFlash};
use nrf_mpsl::Flash;
use rmk::{RawMutex, core_traits::Runnable};

use crate::ink_book::crc;
use core::sync::atomic::{AtomicU8, Ordering::Relaxed};
use rmk::split::pad::{self, Config};
// Request 9 exposes both the drag method and the automatic mouse layer.
const METHODS: u16 = 9;
const DESKTOPS: u16 = 10;
use pad::gesture_profiles::{self, Profiles};
#[path = "profile_record.rs"]
mod profile_record;
use profile_record::{PACKET, RECORD};
const SLOT: u32 = 4096;
use rmk::ble::routes::{self, COMMIT, SAVED as LINK_STATUS};
fn link_report() -> [u8; 48] {
    let mut b = [0u8; 48];
    b[..16].copy_from_slice(&routes::report());
    b[..4].copy_from_slice(b"BLE1");
    b[15] = 0;
    for n in 0..4 {
        let (count, gaps) = rmk::ble::motion_stats(n);
        b[16 + n * 8..20 + n * 8].copy_from_slice(&count.to_le_bytes());
        b[20 + n * 8..24 + n * 8].copy_from_slice(&gaps.to_le_bytes());
    }
    b
}
static STATUS: AtomicU8 = AtomicU8::new(2);

fn packet(magic: &[u8; 4], header: u32, c: Config) -> [u8; 60] {
    let mut b = [0; 60];
    b[..4].copy_from_slice(magic);
    b[4..8].copy_from_slice(&header.to_le_bytes());
    b[8..56].copy_from_slice(&c);
    let sum = crc(&b[..56]);
    b[56..].copy_from_slice(&sum.to_le_bytes());
    b
}
fn decode(b: &[u8]) -> Option<(u32, Config)> {
    if b.len() != 60 || &b[..4] != b"TPD1" || b[56..] != crc(&b[..56]).to_le_bytes() {
        return None;
    }
    let c = b[8..56].try_into().ok()?;
    pad::valid(&c).then_some((u32::from_le_bytes(b[4..8].try_into().ok()?), c))
}
pub struct Control;
fn ours(req: Request) -> bool {
    req.request_type == RequestType::Vendor
        && req.recipient == Recipient::Device
        && req.request == 0xb6
        && req.index == 0x584e
}
impl embassy_usb::device::Handler for Control {
    fn control_out(&mut self, req: Request, data: &[u8]) -> Option<OutResponse> {
        if ours(req) && req.value == DESKTOPS {
            let Some((c, profiles)) = profile_record::unpack(data) else {
                return Some(OutResponse::Rejected);
            };
            if req.length as usize != PACKET
                || !pad::valid(&c)
                || c[1] & pad::DRAG_METHOD == 0
                || c[47] == 0
            {
                return Some(OutResponse::Rejected);
            }
            STATUS.store(0, Relaxed);
            pad::apply(c, profiles);
            COMMIT.signal(());
            return Some(OutResponse::Accepted);
        }
        if ours(req) && req.value == 8 {
            if req.length != 5
                || data.len() != 5
                || &data[..4] != b"BLE1"
                || !(1..=3).contains(&data[4])
            {
                return Some(OutResponse::Rejected);
            }
            LINK_STATUS.store(0, Relaxed);
            rmk::ble::set_host_limit(data[4]);
            COMMIT.signal(());
            return Some(OutResponse::Accepted);
        }
        // A host hint cannot turn on automatic mode or replace another setting.
        if ours(req) && req.value == 6 && req.length == 5 {
            let (mut c, profiles) = pad::snapshot();
            if data.len() != 5 || &data[..4] != b"OSM1" || data[4] > 2 || c[46] & 128 == 0 {
                return Some(OutResponse::Rejected);
            }
            if c[46] != (128 | data[4]) {
                c[46] = 128 | data[4];
                STATUS.store(0, Relaxed);
                pad::apply(c, profiles);
                COMMIT.signal(());
            }
            return Some(OutResponse::Accepted);
        }
        if !ours(req) || !matches!(req.value, 0 | 7 | METHODS) {
            return None;
        }
        let Some((0x3000, mut c)) = decode(data) else {
            return Some(OutResponse::Rejected);
        };
        if req.value == METHODS {
            if c[1] & pad::DRAG_METHOD == 0 {
                return Some(OutResponse::Rejected);
            }
        } else {
            c[1] = (c[1] & !pad::DRAG_METHOD) | (pad::get()[1] & pad::DRAG_METHOD);
        }
        // Older clients only see the original 47 settings bytes.
        if req.value == 0 {
            c[47] = pad::get()[47];
        } else if c[47] == 0 {
            return Some(OutResponse::Rejected);
        }
        // A legacy client cannot identify a destination OS. Allow global
        // settings but reject edits that would silently overwrite a profile.
        if c[16..46] != pad::active_config()[16..46] {
            return Some(OutResponse::Rejected);
        }
        let (old, profiles) = pad::snapshot();
        c[16..46].copy_from_slice(&old[16..46]);
        STATUS.store(0, Relaxed);
        pad::apply(c, profiles);
        COMMIT.signal(());
        Some(OutResponse::Accepted)
    }
    fn control_in<'a>(&'a mut self, req: Request, buf: &'a mut [u8]) -> Option<InResponse<'a>> {
        if ours(req) && req.value == 8 && req.length == 48 && buf.len() >= 48 {
            buf[..48].copy_from_slice(&link_report());
            return Some(InResponse::Accepted(&buf[..48]));
        }
        if ours(req) && req.value == 6 && req.length == 5 && buf.len() >= 5 {
            buf[..4].copy_from_slice(b"OSM1");
            buf[4] = pad::get()[46];
            return Some(InResponse::Accepted(&buf[..5]));
        }
        if ours(req) && req.value == 5 && req.length == 4 && buf.len() >= 4 {
            buf[..4].copy_from_slice(b"OSM1");
            return Some(InResponse::Accepted(&buf[..4]));
        }
        if ours(req)
            && req.value == DESKTOPS
            && req.length as usize == PACKET
            && buf.len() >= PACKET
        {
            let (c, profiles) = pad::snapshot();
            let flags = STATUS.load(Relaxed) + pad::synced() as u8;
            buf[..PACKET].copy_from_slice(&profile_record::pack(flags, c, profiles));
            return Some(InResponse::Accepted(&buf[..PACKET]));
        }
        if !ours(req) || buf.len() < 60 || req.length != 60 {
            return None;
        }
        let flags = STATUS.load(Relaxed) as u32 + pad::synced() as u32;
        let bytes = match req.value {
            2..=4 => {
                let (header, data) = rmk::split::pad_trace::read(req.value);
                packet(b"TPT1", header, data)
            }
            0 | 7 | METHODS => {
                let mut c = pad::active_config();
                if req.value != METHODS {
                    c[1] &= !pad::DRAG_METHOD;
                }
                if req.value == 0 {
                    c[47] = 0;
                }
                packet(b"TPD1", 0x3000 + flags, c)
            }
            1 => {
                let (mut config, health, _) = pad::display();
                config[1] &= !pad::DRAG_METHOD;
                config[47] = 0;
                packet(b"TPH1", 0x3000 + flags + ((health as u32) << 16), config)
            }
            _ => return Some(InResponse::Rejected),
        };
        buf[..60].copy_from_slice(&bytes);
        Some(InResponse::Accepted(&buf[..60]))
    }
}
use rmk::ble::host_os;
fn os_entry(bits: u32) -> [u8; 8] {
    let [a, b, c, _] = bits.to_le_bytes();
    let mut entry = [0xa9, a, b, c, 0, 0, 0, 0];
    let sum = crc(&entry[..4]);
    entry[4..].copy_from_slice(&sum.to_le_bytes());
    entry
}
pub struct Store<'a> {
    flash: Partition<'a, RawMutex, Flash<'static>>,
    generation: u32,
    tail: u32,
    saved: Config,
    profiles: Profiles,
    limit: u8,
    os: u32,
}
impl<'a> Store<'a> {
    pub fn new(shared: &'a Mutex<RawMutex, Flash<'static>>) -> Self {
        Self {
            flash: Partition::new(shared, 0xdc000, 2 * SLOT),
            generation: 0,
            tail: SLOT,
            saved: pad::DEFAULT,
            profiles: gesture_profiles::migrate(&pad::DEFAULT),
            limit: 3,
            os: 0,
        }
    }
    pub async fn restore(&mut self) {
        for i in 0..2 {
            let mut b = [0; RECORD];
            if self.flash.read(i * SLOT, &mut b).await.is_ok()
                && let Some((n, c)) = decode(&b[..60])
                && let Some(profiles) = profile_record::load(&b, &c)
                && (b[60..68] == [255; 8]
                    || (&b[60..63] == b"BT1"
                        && (1..=3).contains(&(b[63] & 127))
                        && b[64..68] == crc(&b[..64]).to_le_bytes()))
                && n > self.generation
                && n % 2 == i
            {
                self.generation = n;
                self.saved = c;
                self.profiles = profiles;
                self.tail = if &b[76..80] == profile_record::EXT {
                    RECORD as u32
                } else {
                    80
                };
                self.limit = if b[63] == 255 { 3 } else { b[63] };
                if &b[68..72] == b"USB1" && b[72..76] == crc(&b[..72]).to_le_bytes() {
                    self.limit |= 128;
                }
            }
        }
        // Migrate the method only. Never turn dragging back on if the user disabled it.
        if self.saved[1] & pad::DRAG_METHOD == 0 {
            self.saved[1] |= pad::HOLD_ONLY;
        }
        if self.saved[47] == 0 {
            self.saved[47] = 1;
        }
        // Append small route-only changes after the last complete configuration.
        if self.generation != 0 {
            if self.tail == RECORD as u32 {
                let mut raw = [0; 8];
                if self
                    .flash
                    .read((self.generation % 2) * SLOT + 80, &mut raw)
                    .await
                    .is_ok()
                {
                    let bits = u32::from_le_bytes([raw[1], raw[2], raw[3], 0]);
                    if host_os::valid(bits) && raw == os_entry(bits) {
                        self.os = bits;
                    }
                }
            }
            while self.tail + 8 <= SLOT {
                let mut entry = [0; 8];
                if self
                    .flash
                    .read((self.generation % 2) * SLOT + self.tail, &mut entry)
                    .await
                    .is_err()
                {
                    self.tail = SLOT;
                    break;
                }
                if entry == [255; 8] {
                    break;
                }
                if &entry[..3] == b"RT1"
                    && (1..=3).contains(&(entry[3] & 127))
                    && entry[4..] == crc(&entry[..4]).to_le_bytes()
                {
                    self.limit = entry[3];
                } else if entry[0] == 0xa9 {
                    let bits = u32::from_le_bytes([entry[1], entry[2], entry[3], 0]);
                    if host_os::valid(bits) && entry == os_entry(bits) {
                        self.os = bits
                    }
                }
                self.tail += 8;
            }
        }
        routes::restore(self.limit);
        pad::apply(self.saved, self.profiles);
        host_os::restore(self.os);
    }
    async fn save(&mut self, c: Config, profiles: Profiles, limit: u8, os: u32) -> bool {
        if self.saved == c && self.profiles == profiles && self.limit == limit && self.os == os {
            return true;
        }
        if self.saved == c
            && self.profiles == profiles
            && (self.limit == limit || self.os == os)
            && self.tail + 8 <= SLOT
        {
            let addr = (self.generation % 2) * SLOT + self.tail;
            let mut entry = [b'R', b'T', b'1', limit, 0, 0, 0, 0];
            let sum = crc(&entry[..4]);
            entry[4..].copy_from_slice(&sum.to_le_bytes());
            if self.os != os {
                entry = os_entry(os)
            }
            let mut check = [0; 8];
            if self.flash.write(addr, &entry).await.is_ok()
                && self.flash.read(addr, &mut check).await.is_ok()
                && check == entry
            {
                self.tail += 8;
                self.limit = limit;
                self.os = os;
                return true;
            }
            // Never append past a failed write, rotate to the other page.
            self.tail = SLOT;
        }
        let Some(n) = self.generation.checked_add(1) else {
            return false;
        };
        let addr = (n % 2) * SLOT;
        // Keep R39's complete 60-byte record as a readable prefix.
        let mut b = [255u8; RECORD];
        b[..60].copy_from_slice(&packet(b"TPD1", n, c));
        b[60..63].copy_from_slice(b"BT1");
        b[63] = limit & 127;
        let sum = crc(&b[..64]);
        b[64..68].copy_from_slice(&sum.to_le_bytes());
        // Preserve the R42 record including its original CRC for rollback.
        b[68..72].copy_from_slice(if limit & 128 != 0 { b"USB1" } else { b"USB0" });
        let final_crc = crc(&b[..72]);
        b[72..76].copy_from_slice(&final_crc.to_le_bytes());
        b[80..88].copy_from_slice(&os_entry(os));
        profile_record::seal(&mut b, profiles);
        let mut check = [0; RECORD];
        if self.flash.erase(addr, addr + SLOT).await.is_err()
            || self.flash.write(addr + 76, &b[76..]).await.is_err()
            || self.flash.write(addr, &b[..76]).await.is_err()
            || self.flash.read(addr, &mut check).await.is_err()
            || check != b
        {
            return false;
        }
        self.saved = c;
        self.generation = n;
        self.profiles = profiles;
        self.tail = RECORD as u32;
        self.limit = limit;
        self.os = os;
        true
    }
}
impl Runnable for Store<'_> {
    async fn run(&mut self) -> ! {
        loop {
            COMMIT.wait().await;
            while embassy_time::with_timeout(
                embassy_time::Duration::from_millis(800),
                COMMIT.wait(),
            )
            .await
            .is_ok()
            {}
            let (c, profiles) = pad::snapshot();
            let limit = routes::settings();
            let os = host_os::packed();
            let ok = self.save(c, profiles, limit, os).await;
            if routes::settings() == limit && host_os::packed() == os {
                LINK_STATUS.store(if ok { 2 } else { 4 }, Relaxed);
            }
            if pad::snapshot() == (c, profiles) {
                STATUS.store(if ok { 2 } else { 4 }, Relaxed);
            }
            if !pad::synced() {
                pad::SEND.signal(())
            }
        }
    }
}
