// NXTKB upgrade v1: product, PCB, side (0 left, 1 right), semver,
// factory DEVICEID (LE), request id (LE). Never infer a peer from our build.
use crate::RawMutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Timer, with_timeout};
use embassy_usb::class::hid::{
    HidBootProtocol, HidSubclass, ReportId,
    device::{Config, HidWriter, RequestHandler, State},
};
use embassy_usb::control::OutResponse;
use rmk_types::protocol::rynk::RynkError;
use static_cell::StaticCell;

pub(crate) type Record = [u8; 16];
const PRODUCT: u8 = 2;
const PCB: u8 = if cfg!(feature = "nxtkb-classic") {
    1
} else {
    2
};
pub const BUILD: u8 = if cfg!(feature = "nxtkb-classic") { 71 } else { 70 };
static USB_BOOT: Signal<RawMutex, ()> = Signal::new();
static REQUEST: Signal<RawMutex, (Instant, bool, Record)> = Signal::new();
pub(crate) static ANSWER: Signal<RawMutex, Record> = Signal::new();
static SINGLE: embassy_sync::mutex::Mutex<RawMutex, ()> = embassy_sync::mutex::Mutex::new(());

fn uid() -> [u8; 8] {
    let ficr = embassy_nrf::pac::FICR;
    ((ficr.deviceid(0).read() as u64) | ((ficr.deviceid(1).read() as u64) << 32)).to_le_bytes()
}
pub const fn marker(side: u8) -> [u8; 12] {
    [
        b'N', b'X', b'R', b'M', 1, PRODUCT, PCB, side, 0, 0, BUILD, 0xA5,
    ]
}
pub(crate) fn local(side: u8) -> Record {
    // Defined by the final application, so dead-code elimination cannot
    // accidentally include the opposite half's marker.
    unsafe extern "C" {
        static NXRM_IMAGE: [u8; 12];
    }
    // SAFETY: the immutable static is provided by both firmware entrypoints.
    let marker = unsafe { core::ptr::read_volatile(&raw const NXRM_IMAGE) };
    debug_assert_eq!(marker[7], side);
    let mut r = [0; 16];
    r[..6].copy_from_slice(&marker[5..11]);
    r[6..14].copy_from_slice(&uid());
    r
}
pub(crate) async fn outgoing() -> super::SplitMessage {
    loop {
        let (at, boot, id) = REQUEST.wait().await;
        if at.elapsed().as_millis() < 900 {
            return super::SplitMessage::NxQuery(boot, id);
        }
    }
}
pub(crate) async fn remote(mut id: Record, boot: bool) -> Result<Record, RynkError> {
    let _guard = SINGLE.try_lock().map_err(|_| RynkError::Busy)?;
    let at = Instant::now();
    id[14..].copy_from_slice(&(at.as_ticks() as u16).to_le_bytes());
    ANSWER.reset();
    REQUEST.signal((at, boot, id));
    let result = with_timeout(Duration::from_millis(1300), async {
        loop {
            let r = ANSWER.wait().await;
            if r[14..] == id[14..] && r[2] == 1 && (!boot || id == r) {
                return r;
            }
        }
    })
    .await;
    REQUEST.reset();
    result.map_err(|_| RynkError::NotReady)
}
pub(crate) async fn reboot(ota: bool) -> ! {
    // Let the control transfer or Rynk response drain before the reset.
    Timer::after_millis(if ota { 450 } else { 180 }).await;
    embassy_nrf::pac::POWER
        .gpregret()
        .write_value(embassy_nrf::pac::power::regs::Gpregret(if ota {
            0xA8
        } else {
            0x57
        }));
    cortex_m::peripheral::SCB::sys_reset()
}
use super::pair::{self, Id};
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};
// 0 unavailable, 1 empty, 2 saved locally, 3 handshake verified, 4 identity mismatch.
static LOCAL_PAIR: AtomicU8 = AtomicU8::new(0);
static MISMATCH: AtomicBool = AtomicBool::new(false);
pub(crate) fn mismatch() {
    MISMATCH.store(true, Ordering::Release);
}
pub(crate) fn binding_status() -> [u8; 2] {
    let state = if !crate::storage::writable() || STATE_PAIR.load(Ordering::Acquire) != 1 {
        0
    } else if is_verified() {
        3
    } else if MISMATCH.load(Ordering::Acquire) {
        4
    } else {
        LOCAL_PAIR.load(Ordering::Acquire)
    };
    [1, state]
}
static VERIFIED: AtomicBool = AtomicBool::new(false);
static STATE_PAIR: AtomicU8 = AtomicU8::new(0);
static SAVE: Signal<RawMutex, [u8; 12]> = Signal::new();
static MATE: embassy_sync::blocking_mutex::Mutex<RawMutex, core::cell::Cell<Id>> =
    embassy_sync::blocking_mutex::Mutex::new(core::cell::Cell::new([0; 8]));
pub(crate) fn is_verified() -> bool {
    VERIFIED.load(Ordering::Acquire)
}
pub(crate) fn verified(value: bool) {
    if value { MISMATCH.store(false, Ordering::Release); }
    VERIFIED.store(value, Ordering::Release)
}
pub(crate) fn identity(side: u8) -> [u8; 12] {
    pair::identity(PRODUCT, PCB, side, uid())
}
pub(crate) fn expected(side: u8) -> [u8; 12] {
    pair::identity(PRODUCT, PCB, side, MATE.lock(|x| x.get()))
}
pub(crate) async fn fixed_address(side: u8) -> [u8; 6] {
    while STATE_PAIR.load(Ordering::Acquire) == 0 {
        Timer::after_millis(50).await;
    }
    let id = MATE.lock(|x| x.get());
    if !pair::valid(id) {
        return core::future::pending().await;
    }
    pair::address(id, PRODUCT, side)
}
async fn manage_pair(side: u8) {
    use crate::storage::{read_user_data, schema::StorageItem, store};
    use crate::storage::{read, schema::{StorageKey,StorageValue}};
    let local = match read(StorageKey::UserData(pair::SLOT)).await {
        Ok(None) => 1,
        Ok(Some(StorageValue::UserData(bytes))) => {
            if let Some(id) = pair::mate(&bytes, identity(side)) {
                MATE.lock(|x| x.set(id));
                2
            } else {
                4
            }
        }
        _ => 0,
    };
    LOCAL_PAIR.store(local, Ordering::Release);
    STATE_PAIR.store(1, Ordering::Release);
    loop {
        let bytes = SAVE.wait().await;
        let data = heapless::Vec::from_slice(&bytes).unwrap();
        if store(StorageItem::UserData {
            slot: pair::SLOT,
            data,
        })
        .await
        .is_ok()
            && read_user_data(pair::SLOT).await.as_deref() == Some(&bytes[..])
        {
            STATE_PAIR.store(3, Ordering::Release);
            Timer::after_millis(1600).await;
            cortex_m::peripheral::SCB::sys_reset();
        }
        STATE_PAIR.store(4, Ordering::Release);
    }
}
pub(crate) async fn usb_reset(side: u8) {
    embassy_futures::select::select(manage_pair(side), USB_BOOT.wait()).await;
    reboot(false).await
}
// Distinct from ZMK NXU1. SET must echo a recent GET from this very device.
// No write to GPREGRET, flash or other state on enumeration or invalid SET.
struct Update {
    side: u8,
    challenge: Option<(Instant, [u8; 32])>,
    last: Option<(Instant, [u8; 32])>,
}
impl RequestHandler for Update {
    fn get_report(&mut self, id: ReportId, buf: &mut [u8]) -> Option<usize> {
        if matches!(id, ReportId::Feature(3)) && buf.len() >= 32 {
            let (found, expected, writable) = crate::storage::schema_report();
            buf[..32].fill(0);
            buf[..5].copy_from_slice(b"\x03NXS1");
            buf[5] = self.side;
            buf[6] = writable as u8;
            buf[7..11].copy_from_slice(&found.to_le_bytes());
            buf[11..15].copy_from_slice(&expected.to_le_bytes());
            return Some(32);
        }
        if matches!(id, ReportId::Feature(2)) && buf.len() >= 32 {
            let mut packet = [0u8; 32];
            packet[..6].copy_from_slice(b"\x02NXP1\0");
            packet[6..18].copy_from_slice(&identity(self.side));
            packet[18..26].copy_from_slice(&MATE.lock(|x| x.get()));
            packet[26] = STATE_PAIR.load(Ordering::Acquire);
            packet[27] = is_verified() as u8;
            let now = Instant::now();
            packet[28..].copy_from_slice(&(now.as_ticks() as u32).to_le_bytes());
            buf[..32].copy_from_slice(&packet);
            self.challenge = Some((now, packet));
            return Some(32);
        }
        if !matches!(id, ReportId::Feature(1)) || buf.len() < 32 {
            return None;
        }
        let mut packet = [0; 32];
        packet[0] = 1;
        packet[1..5].copy_from_slice(b"NXR1");
        packet[6..22].copy_from_slice(&local(self.side));
        let now = Instant::now();
        packet[22..30].copy_from_slice(&now.as_ticks().to_le_bytes());
        buf[..32].copy_from_slice(&packet);
        packet[5] = 0x57;
        self.last = Some((now, packet));
        Some(32)
    }
    fn set_report(&mut self, id: ReportId, data: &[u8]) -> OutResponse {
        if matches!(id, ReportId::Feature(2)) {
            let Some((at, packet)) = self.challenge.take() else {
                return OutResponse::Rejected;
            };
            if data.len() != 32 || at.elapsed().as_millis() > 3000 || !matches!(packet[26], 1 | 4) {
                return OutResponse::Rejected;
            }
            let Some(peer) = pair::request(&packet, data, identity(self.side)) else {
                return OutResponse::Rejected;
            };
            if STATE_PAIR
                .compare_exchange(packet[26], 2, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                return OutResponse::Rejected;
            }
            SAVE.signal(peer);
            return OutResponse::Accepted;
        }
        if matches!(id, ReportId::Feature(1))
            && self
                .last
                .take()
                .is_some_and(|(t, p)| t.elapsed().as_millis() < 3000 && data.len() == 32
                    && data[..22] == p[..22] && data[30..] == p[30..]
                    && super::presence::take_usb(&data[22..30]))
        {
            USB_BOOT.signal(());
            OutResponse::Accepted
        } else {
            OutResponse::Rejected
        }
    }
}
pub(crate) fn register<D: embassy_usb::driver::Driver<'static>>(
    builder: &mut embassy_usb::Builder<'static, D>,
    side: u8,
) {
    static STATE: StaticCell<State<'static>> = StaticCell::new();
    static HANDLER: StaticCell<Update> = StaticCell::new();
    let cfg = Config {
        report_descriptor: &[
            0x06, 0x68, 0xff, 0x09, 1, 0xa1, 1, 0x85, 1, 0x09, 2, 0x15, 0, 0x26, 0xff, 0, 0x75, 8,
            0x95, 31, 0xb1, 2, 0x85, 2, 0x09, 3, 0x95, 31, 0xb1, 2, 0x85, 3, 0x09, 4, 0x95, 31, 0xb1, 2, 0xc0,
        ],
        request_handler: Some(HANDLER.init(Update {
            side,
            last: None,
            challenge: None,
        })),
        hid_subclass: HidSubclass::No,
        hid_boot_protocol: HidBootProtocol::None,
        interface_name: None,
        poll_ms: 64,
        max_packet_size: 32,
    };
    let _ = HidWriter::<_, 32>::new(builder, STATE.init(State::new()), cfg);
}
pub(crate) fn peripheral_serial() -> heapless::String<{ rmk_types::DEVICE_INFO_STRING_MAX_LEN }> {
    use core::fmt::Write;
    let mut id = heapless::String::new();
    write!(id, "nxr:{:016x}", u64::from_le_bytes(uid())).unwrap();
    id
}
