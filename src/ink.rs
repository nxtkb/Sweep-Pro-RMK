use crate::ink_book::{Book, MAX, crc, valid};
use crate::render::{FRAME_SIZE, Frame, VisualState};
use embassy_embedded_hal::flash::partition::Partition;
use embassy_sync::{mutex::Mutex, signal::Signal};
use embassy_usb::control::{InResponse, OutResponse, Recipient, Request, RequestType};
use embedded_storage_async::nor_flash::{NorFlash, ReadNorFlash};
use nrf_mpsl::Flash;
use rmk::{RawMutex, core_traits::Runnable};

const SLOT: u32 = 0x6000;
static ACTIVE: Mutex<RawMutex, Book> = Mutex::new(Book::new());
pub static CHANGED: Signal<RawMutex, ()> = Signal::new();
static COMMIT: Signal<RawMutex, ()> = Signal::new();

pub fn advance() {
    if ACTIVE.try_lock().unwrap().advance() {
        CHANGED.signal(());
    }
}

pub fn draw(out: &mut Frame, state: VisualState) {
    ACTIVE.try_lock().unwrap().draw(&mut out.0, |pixels| {
        let mut frame = Frame([255; FRAME_SIZE]);
        frame.render(state);
        pixels.copy_from_slice(&frame.0);
    });
}

struct Upload {
    bytes: [u8; MAX],
    received: usize,
    length: usize,
    checksum: u32,
    status: u8,
}

static STAGING: Mutex<RawMutex, Upload> = Mutex::new(Upload {
    bytes: [0; MAX],
    received: 0,
    length: 0,
    checksum: 0,
    status: 0,
});

fn word(data: &[u8]) -> u32 {
    u32::from_le_bytes(data[..4].try_into().unwrap())
}

impl Upload {
    fn accept(&mut self, value: u16, data: &[u8]) -> bool {
        if self.status == 2 {
            return false;
        }
        if value == 0xffff && data.len() == 8 {
            let length = word(data) as usize;
            if length < 4 || length > MAX || length % 4 != 0 {
                return false;
            }
            self.length = length;
            self.checksum = word(&data[4..]);
            self.received = 0;
            self.status = 1;
            return true;
        }
        if self.status != 1 {
            return false;
        }
        if value == 0xfffe
            && data.len() == 4
            && word(data) == self.checksum
            && self.received == self.length
        {
            self.status = 2;
            COMMIT.signal(());
            return true;
        }
        if value as usize != self.received
            || data.is_empty()
            || self.received + data.len() > self.length
        {
            return false;
        }
        self.bytes[self.received..self.received + data.len()].copy_from_slice(data);
        self.received += data.len();
        true
    }
}

pub struct Control;
fn ours(req: Request) -> bool {
    req.request_type == RequestType::Vendor
        && req.recipient == Recipient::Device
        && req.request == 0xb5
        && req.index == 0x584e
}
impl embassy_usb::device::Handler for Control {
    fn control_out(&mut self, req: Request, data: &[u8]) -> Option<OutResponse> {
        if !ours(req) {
            return None;
        }
        Some(
            if STAGING
                .try_lock()
                .is_ok_and(|mut stage| stage.accept(req.value, data))
            {
                OutResponse::Accepted
            } else {
                OutResponse::Rejected
            },
        )
    }
    fn control_in<'a>(&'a mut self, req: Request, buf: &'a mut [u8]) -> Option<InResponse<'a>> {
        if !ours(req) {
            return None;
        }
        buf[..12].copy_from_slice(b"INK1\x02\x06\x98\x98\0\0\0\0");
        if let Ok(stage) = STAGING.try_lock() {
            buf[4] = stage.status;
            buf[8..12].copy_from_slice(&stage.checksum.to_le_bytes());
        }
        Some(InResponse::Accepted(&buf[..12]))
    }
}

pub struct Store<'a> {
    flash: Partition<'a, RawMutex, Flash<'static>>,
    generation: u32,
    slot: u32,
}

impl<'a> Store<'a> {
    pub fn new(shared: &'a Mutex<RawMutex, Flash<'static>>) -> Self {
        Self {
            flash: Partition::new(shared, 0xd0000, 2 * SLOT),
            generation: 0,
            slot: SLOT,
        }
    }
    pub async fn restore(&mut self) {
        let mut stage = STAGING.lock().await;
        for base in [0, SLOT] {
            let mut header = [0; 20];
            if self.flash.read(base, &mut header).await.is_err()
                || &header[..4] != b"INK1"
                || crc(&header[..16]) != word(&header[16..])
            {
                continue;
            }
            let generation = word(&header[4..]);
            let length = word(&header[8..]) as usize;
            if generation <= self.generation || length > MAX {
                continue;
            }
            let bytes = &mut stage.bytes[..length];
            if self.flash.read(base + 20, bytes).await.is_ok()
                && valid(bytes)
                && crc(bytes) == word(&header[12..])
            {
                ACTIVE.try_lock().unwrap().load(bytes);
                self.generation = generation;
                self.slot = base;
            }
        }
    }
    async fn save(&mut self, data: &[u8], checksum: u32) -> Result<(), ()> {
        if !valid(data) || crc(data) != checksum {
            return Err(());
        }
        if ACTIVE.try_lock().unwrap().bytes[..data.len()] == *data {
            return Ok(());
        }
        let base = SLOT - self.slot;
        let generation = self.generation.checked_add(1).ok_or(())?;
        let mut header = [0; 20];
        header[..4].copy_from_slice(b"INK1");
        header[4..8].copy_from_slice(&generation.to_le_bytes());
        header[8..12].copy_from_slice(&(data.len() as u32).to_le_bytes());
        header[12..16].copy_from_slice(&checksum.to_le_bytes());
        let check = crc(&header[..16]);
        header[16..].copy_from_slice(&check.to_le_bytes());
        let end = (20 + data.len()).div_ceil(4096) as u32 * 4096;
        for offset in (0..end).step_by(4096) {
            self.flash
                .erase(base + offset, base + offset + 4096)
                .await
                .map_err(|_| ())?;
        }
        let mut verify = [0; 256];
        for (index, chunk) in data.chunks(256).enumerate() {
            let address = base + 20 + (index * 256) as u32;
            self.flash.write(address, chunk).await.map_err(|_| ())?;
            self.flash
                .read(address, &mut verify[..chunk.len()])
                .await
                .map_err(|_| ())?;
            if &verify[..chunk.len()] != chunk {
                return Err(());
            }
        }
        self.flash.write(base, &header).await.map_err(|_| ())?;
        self.flash
            .read(base, &mut verify[..20])
            .await
            .map_err(|_| ())?;
        if verify[..20] != header {
            return Err(());
        }
        self.slot = base;
        self.generation = generation;
        Ok(())
    }
}
impl Runnable for Store<'_> {
    async fn run(&mut self) -> ! {
        loop {
            COMMIT.wait().await;
            let mut stage = STAGING.lock().await;
            let data = &stage.bytes[..stage.length];
            if self.save(data, stage.checksum).await.is_ok() {
                ACTIVE.try_lock().unwrap().load(data);
                CHANGED.signal(());
                stage.status = 3;
            } else {
                stage.status = 4;
            }
        }
    }
}
