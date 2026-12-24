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
pub const BUILD: u8 = 59;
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
pub(crate) async fn usb_reset() {
    USB_BOOT.wait().await;
    reboot(false).await
}

// Distinct from ZMK NXU1. SET must echo a recent GET from this very device.
// No write to GPREGRET, flash or other state on enumeration or invalid SET.
struct Update {
    side: u8,
    last: Option<(Instant, [u8; 32])>,
}
impl RequestHandler for Update {
    fn get_report(&mut self, id: ReportId, buf: &mut [u8]) -> Option<usize> {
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
        if matches!(id, ReportId::Feature(1))
            && self
                .last
                .take()
                .is_some_and(|(t, p)| t.elapsed().as_millis() < 3000 && data == p)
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
            0x95, 31, 0xb1, 2, 0xc0,
        ],
        request_handler: Some(HANDLER.init(Update { side, last: None })),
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
