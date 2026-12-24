use crate::ink_book::{Book, MAX, crc, valid};
use crate::render::{FRAME_SIZE, Frame, VisualState};
use embassy_embedded_hal::flash::partition::Partition;
use embassy_sync::{mutex::Mutex, signal::Signal};
use embassy_usb::control::{InResponse, OutResponse, Recipient, Request, RequestType};
use embedded_storage_async::nor_flash::{NorFlash, ReadNorFlash};
use nrf_mpsl::Flash;
use rmk::{RawMutex, core_traits::Runnable};

#[path = "ink_clock.rs"]
mod clock;
#[path = "ink_trackpad.rs"]
mod trackpad;
#[path = "ink_typing.rs"]
mod typing;
static TYPING: Mutex<RawMutex, typing::Stats> = Mutex::new(typing::Stats::new());
use embassy_time::Instant;
static CLOCK: Mutex<RawMutex, Option<clock::Clock>> = Mutex::new(None);

#[path = "ink_links.rs"]
mod links;
use crate::ink_book::{HIGH, LEGACY, NAMES, decode_names, encode_names, next_bank};
use rmk::ble::routes;
static ACTIVE: Mutex<RawMutex, Book> = Mutex::new(Book::new());
pub static CHANGED: Signal<RawMutex, ()> = Signal::new();
static COMMIT: Signal<RawMutex, ()> = Signal::new();

fn timing() -> (u64, Option<u64>) {
    let now = Instant::now().as_millis();
    let local = CLOCK.try_lock().unwrap().and_then(|c| c.time(now));
    (now, local)
}

pub fn record_key() {
    let (now, local) = timing();
    let wake = TYPING.try_lock().unwrap().press(now, local);
    if wake && ACTIVE.try_lock().unwrap().typing_template().is_some() {
        CHANGED.signal(());
    }
}

pub fn advance() {
    if ACTIVE.try_lock().unwrap().advance() {
        CHANGED.signal(());
    }
}

pub fn draw(out: &mut Frame, state: VisualState) -> Option<u64> {
    let book = ACTIVE.try_lock().unwrap();
    if book.links() {
        let (status, names, _) = routes::links_page();
        links::draw(&mut out.0, &status, &names);
        // Poll only this page. The screen task skips unchanged frames.
        return Some(Instant::now().as_millis() + 1000);
    }
    if let Some((layout, template)) = book.trackpad_template() {
        let (config, health, expiry) = rmk::split::pad::display();
        out.0.copy_from_slice(template);
        trackpad::draw(&mut out.0, layout, &config, health);
        return expiry;
    }
    if let Some((layout, template)) = book.typing_template() {
        let (now, local) = timing();
        let (values, next) = TYPING.try_lock().unwrap().snapshot(now, local);
        out.0.copy_from_slice(template);
        typing::draw(&mut out.0, layout, values);
        return next;
    }
    if let Some(template) = book.clock_template() {
        let now = Instant::now().as_millis();
        let value = *CLOCK.try_lock().unwrap();
        clock::draw(&mut out.0, template, value, now);
        return value.and_then(|c| c.next(now));
    }
    book.draw(&mut out.0, |pixels| {
        let mut frame = Frame([255; FRAME_SIZE]);
        frame.render(state);
        pixels.copy_from_slice(&frame.0);
    });
    None
}

struct Upload {
    live: bool,
    bytes: [u8; MAX],
    received: usize,
    length: usize,
    checksum: u32,
    status: u8,
}

static STAGING: Mutex<RawMutex, Upload> = Mutex::new(Upload {
    live: false,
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
        if matches!(value, 0xffff | 0xfffd) && data.len() == 8 {
            let length = word(data) as usize;
            if length < 4 || length > MAX || length % 4 != 0 {
                return false;
            }
            self.live = value == 0xfffd;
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

// Separate staging keeps partial wireless updates out of USB book uploads.
pub fn monitor(packet: &[u8]) -> Option<[u8; 4]> {
    use crate::ink_wire::Receiver;
    static RX: Mutex<RawMutex, Receiver> = Mutex::new(Receiver::new());
    let mut book = ACTIVE.try_lock().ok()?;
    let (reply, changed) = RX.try_lock().ok()?.accept(&mut book, packet)?;
    if changed {
        CHANGED.signal(());
    }
    Some(reply)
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
        // Calibration is independent of page uploads and never writes flash.
        if req.value == 0xfffc {
            let Some(value) = clock::Clock::sync(data, Instant::now().as_millis()) else {
                return Some(OutResponse::Rejected);
            };
            *CLOCK.try_lock().unwrap() = Some(value);
            let book = ACTIVE.try_lock().unwrap();
            if book.clock_template().is_some() || book.typing_template().is_some() {
                CHANGED.signal(());
            }
            return Some(OutResponse::Accepted);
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
        // Read-only per-refresh timing. Keep EPD1 unchanged for existing apps.
        let slot = req.value.wrapping_sub(0x4700) as usize;
        let len = crate::epd_timing::PACKET;
        if slot < crate::epd_timing::SLOTS && req.length as usize == len && buf.len() >= len {
            buf[..len].copy_from_slice(&crate::screen::read_time(slot));
            return Some(InResponse::Accepted(&buf[..len]));
        }
        if req.value == 5 && req.length == 5 && buf.len() >= 5 {
            buf[..5].copy_from_slice(&crate::epd_health::report());
            return Some(InResponse::Accepted(&buf[..5]));
        }
        if req.value == 4 && req.length == 16 && buf.len() >= 16 {
            let (now, local) = timing();
            let (stats, _) = TYPING.try_lock().unwrap().snapshot(now, local);
            buf[..4].copy_from_slice(b"TYP1");
            buf[4..8].copy_from_slice(&stats.keys.to_le_bytes());
            buf[8..12].copy_from_slice(&stats.seconds.to_le_bytes());
            buf[12..16].copy_from_slice(&stats.wpm.to_le_bytes());
            return Some(InResponse::Accepted(&buf[..16]));
        }
        if req.value == 3 && req.length == 4 && buf.len() >= 4 {
            return Some(InResponse::Accepted(b"HOM1"));
        }
        if req.value == 2 && req.length == 4 && buf.len() >= 4 {
            return Some(InResponse::Accepted(b"CLK1"));
        }
        if req.value == 1 && req.length == 8 && buf.len() >= 8 {
            buf[..4].copy_from_slice(b"AI01");
            buf[4..8].copy_from_slice(&ACTIVE.try_lock().unwrap().settings());
            return Some(InResponse::Accepted(&buf[..8]));
        }
        if buf.len() < 12 || req.length != 12 || req.value != 0 {
            return Some(InResponse::Rejected);
        }
        buf[..12].copy_from_slice(b"INK1\x02\x0a\x98\x98\0\0\0\0");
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
    names_generation: u32,
}

impl<'a> Store<'a> {
    pub fn new(shared: &'a Mutex<RawMutex, Flash<'static>>) -> Self {
        Self {
            flash: Partition::new(shared, 0xd0000, 0x18000),
            generation: 0,
            slot: 0,
            names_generation: 0,
        }
    }
    pub async fn restore(&mut self) {
        let mut stage = STAGING.lock().await;
        self.restore_names().await;
        for base in [0, LEGACY, HIGH] {
            let mut header = [0; 20];
            if self.flash.read(base, &mut header).await.is_err()
                || &header[..4] != b"INK1"
                || crc(&header[..16]) != word(&header[16..])
            {
                continue;
            }
            let generation = word(&header[4..]);
            let length = word(&header[8..]) as usize;
            if generation <= self.generation
                || length > MAX
                || (base == LEGACY && length + 20 > 0x6000)
            {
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
    async fn restore_names(&mut self) {
        for bank in 0..2 {
            let mut record = [0u8; 164];
            if self
                .flash
                .read(NAMES + bank * 4096, &mut record)
                .await
                .is_err()
            {
                continue;
            }
            let Some((generation, rows)) = decode_names(&record) else {
                continue;
            };
            if generation <= self.names_generation {
                continue;
            }
            routes::restore_names(rows);
            self.names_generation = generation;
        }
    }
    async fn save_names(&mut self) -> Result<(), ()> {
        let generation = self.names_generation.checked_add(1).ok_or(())?;
        let base = NAMES + (generation % 2) * 4096;
        let record = encode_names(generation, routes::remembered());
        self.flash.erase(base, base + 4096).await.map_err(|_| ())?;
        self.flash.write(base, &record).await.map_err(|_| ())?;
        let mut verify = [0; 164];
        self.flash.read(base, &mut verify).await.map_err(|_| ())?;
        if record != verify {
            return Err(());
        }
        self.names_generation = generation;
        Ok(())
    }
    async fn save(&mut self, data: &[u8], checksum: u32) -> Result<(), ()> {
        if !valid(data) || crc(data) != checksum {
            return Err(());
        }
        if ACTIVE
            .try_lock()
            .is_ok_and(|book| !book.live && book.bytes[..data.len()] == *data)
        {
            return Ok(());
        }
        let base = next_bank(self.slot);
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
            use embassy_futures::select::{Either, select};
            if let Either::Second(_) = select(COMMIT.wait(), routes::NAMES_CHANGED.wait()).await {
                if self.save_names().await.is_err() {
                    embassy_time::Timer::after_secs(2).await;
                    routes::NAMES_CHANGED.signal(());
                }
                continue;
            }
            let mut stage = STAGING.lock().await;
            let data = &stage.bytes[..stage.length];
            if stage.live {
                let ok = crc(data) == stage.checksum && ACTIVE.try_lock().unwrap().update(data);
                if ok {
                    CHANGED.signal(());
                }
                stage.status = if ok { 3 } else { 4 };
            } else if self.save(data, stage.checksum).await.is_ok() {
                ACTIVE.try_lock().unwrap().load(data);
                CHANGED.signal(());
                stage.status = 3;
            } else {
                stage.status = 4;
            }
        }
    }
}
