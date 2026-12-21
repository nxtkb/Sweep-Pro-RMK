use embassy_embedded_hal::flash::partition::Partition;
use embassy_sync::{mutex::Mutex, signal::Signal};
use embassy_usb::control::{InResponse, OutResponse, Recipient, Request, RequestType};
use embedded_storage_async::nor_flash::{NorFlash, ReadNorFlash};
use nrf_mpsl::Flash;
use rmk::{RawMutex, core_traits::Runnable};

use crate::ink_book::crc;
use core::sync::atomic::{AtomicU8, Ordering::Relaxed};
use rmk::split::pad::{self, Config};
const SLOT: u32 = 4096;
static STATUS: AtomicU8 = AtomicU8::new(2);
static COMMIT: Signal<RawMutex, ()> = Signal::new();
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
        // A host hint cannot turn on automatic mode or replace another setting.
        if ours(req) && req.value == 6 && req.length == 5 {
            let mut c = pad::get();
            if data.len() != 5 || &data[..4] != b"OSM1" || data[4] > 2 || c[46] & 128 == 0 {
                return Some(OutResponse::Rejected);
            }
            if c[46] != (128 | data[4]) {
                c[46] = 128 | data[4];
                STATUS.store(0, Relaxed);
                pad::apply(c);
                COMMIT.signal(());
            }
            return Some(OutResponse::Accepted);
        }
        if !ours(req) || !matches!(req.value, 0 | 7) {
            return None;
        }
        let Some((0x3000, mut c)) = decode(data) else {
            return Some(OutResponse::Rejected);
        };
        // Older clients only see the original 47 settings bytes.
        if req.value == 0 {
            c[47] = pad::get()[47];
        } else if c[47] == 0 {
            return Some(OutResponse::Rejected);
        }
        STATUS.store(0, Relaxed);
        pad::apply(c);
        COMMIT.signal(());
        Some(OutResponse::Accepted)
    }
    fn control_in<'a>(&'a mut self, req: Request, buf: &'a mut [u8]) -> Option<InResponse<'a>> {
        if ours(req) && req.value == 6 && req.length == 5 && buf.len() >= 5 {
            buf[..4].copy_from_slice(b"OSM1");
            buf[4] = pad::get()[46];
            return Some(InResponse::Accepted(&buf[..5]));
        }
        if ours(req) && req.value == 5 && req.length == 4 && buf.len() >= 4 {
            buf[..4].copy_from_slice(b"OSM1");
            return Some(InResponse::Accepted(&buf[..4]));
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
            0 | 7 => {
                let mut c = pad::get();
                if req.value == 0 {
                    c[47] = 0;
                }
                packet(b"TPD1", 0x3000 + flags, c)
            }
            1 => {
                let (mut config, health, _) = pad::display();
                config[47] = 0;
                packet(b"TPH1", 0x3000 + flags + ((health as u32) << 16), config)
            }
            _ => return Some(InResponse::Rejected),
        };
        buf[..60].copy_from_slice(&bytes);
        Some(InResponse::Accepted(&buf[..60]))
    }
}
pub struct Store<'a> {
    flash: Partition<'a, RawMutex, Flash<'static>>,
    generation: u32,
    saved: Config,
}
impl<'a> Store<'a> {
    pub fn new(shared: &'a Mutex<RawMutex, Flash<'static>>) -> Self {
        Self {
            flash: Partition::new(shared, 0xdc000, 2 * SLOT),
            generation: 0,
            saved: pad::DEFAULT,
        }
    }
    pub async fn restore(&mut self) {
        for i in 0..2 {
            let mut b = [0; 60];
            if self.flash.read(i * SLOT, &mut b).await.is_ok()
                && let Some((n, c)) = decode(&b)
                && n > self.generation
                && n % 2 == i
            {
                self.generation = n;
                self.saved = c;
            }
        }
        if self.saved[47] == 0 {
            self.saved[47] = 1;
        }
        pad::apply(self.saved);
    }
    async fn save(&mut self, c: Config) -> bool {
        if self.saved == c {
            return true;
        }
        let Some(n) = self.generation.checked_add(1) else {
            return false;
        };
        let addr = (n % 2) * SLOT;
        let b = packet(b"TPD1", n, c);
        let mut check = [0; 60];
        if self.flash.erase(addr, addr + SLOT).await.is_err()
            || self.flash.write(addr, &b).await.is_err()
            || self.flash.read(addr, &mut check).await.is_err()
            || check != b
        {
            return false;
        }
        self.saved = c;
        self.generation = n;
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
            let c = pad::get();
            let ok = self.save(c).await;
            if pad::get() == c {
                STATUS.store(if ok { 2 } else { 4 }, Relaxed);
            }
            if !pad::synced() {
                pad::SEND.signal(())
            }
        }
    }
}
