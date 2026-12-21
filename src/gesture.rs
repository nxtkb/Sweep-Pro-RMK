//! Project-local TPS driver. The stock RawTouch API drops the gesture
//! bytes and disables recognition during init. Keep both in the same scan.
use crate::gesture_map::source;
use embassy_sync::{blocking_mutex::raw::NoopRawMutex, channel::Channel};
use embassy_time::{Instant, Timer};
type Outputs = Channel<NoopRawMutex, Output, 8>;
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use embedded_hal_async::{digital::Wait, i2c::I2c};
use nxtkb_gestures::{
    Action, Gestures, Output,
    iqs::{PACKET, SETTINGS, Sensor},
};
use rmk::{
    core_traits::Runnable,
    event::{
        Axis, AxisEvent, AxisValType, KeyboardEvent, PointingEvent, publish_event,
        publish_event_async,
    },
};
static COMPARE: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static DETAIL: [AtomicU32; 5] = [const { AtomicU32::new(0) }; 5];
static STATS: [AtomicU32; 9] = [const { AtomicU32::new(0) }; 9];
static BAD: [AtomicU32; 5] = [const { AtomicU32::new(0) }; 5];
static MICRO: AtomicU32 = AtomicU32::new(0);
static MAX_STEP: AtomicU32 = AtomicU32::new(0);
static ATI: AtomicU32 = AtomicU32::new(0);
static PHASE: AtomicU32 = AtomicU32::new(0);
// Keep the watchdog independent of TWIM futures, even if a transfer stalls.
use crate::pad_health::{Health, CHECKING};
use embassy_sync::blocking_mutex::Mutex;
use core::cell::RefCell;
static HEALTH: Mutex<rmk::RawMutex, RefCell<Health>> =
    Mutex::new(RefCell::new(Health { failures: 0, state: CHECKING, last_good: 0 }));

fn healthy() {
    HEALTH.lock(|h| h.borrow_mut().good(Instant::now().as_millis()));
}
fn failed() {
    HEALTH.lock(|h| h.borrow_mut().fail());
}

async fn watch() {
    let mut previous = CHECKING;
    let mut last_report = 0;
    log::info!("TPS R9 diagnostics");
    loop {
        Timer::after_millis(1000).await;
        let now = Instant::now().as_millis();
        let status = HEALTH.lock(|h| h.borrow().report(now));
        if status != previous || now - last_report >= 15_000 {
            rmk::split::pad::report_sensor(status);
            if previous != status {
                log::info!("TPS health={} (0 checking, 1 ok, 3 error)", status);
            }
            previous = status;
            last_report = now;
        }
        let [frames, one, delta, invalid, blocked, moves, out, wait, gap] =
            core::array::from_fn(|i| STATS[i].swap(0, Relaxed));
        if invalid > 0 {
            let [status, palm, extra, count, bounds] =
                core::array::from_fn(|i| BAD[i].swap(0, Relaxed));
            log::info!(
                "reject sys0={:#x} palm={} extra={} count={} bounds={}",
                status,
                palm,
                extra,
                count,
                bounds
            );
        }
        let sent = rmk::split::pad::TX_MOTION.swap(0, Relaxed);
        let ati = ATI.swap(0, Relaxed);
        if frames == 0 && wait == 0 && sent == 0 {
            continue;
        }
        let [native_peak, diff_peak, abs_only] =
            core::array::from_fn(|i| COMPARE[i].swap(0, Relaxed));
        log::info!(
            "R9 compare rel_max={} diff_max={} abs_only={}",
            native_peak,
            diff_peak,
            abs_only
        );
        let [same, filtered, edge, unchanged, jump] =
            core::array::from_fn(|i| DETAIL[i].swap(0, Relaxed));
        log::info!(
            "sample same={} abs_without_rel={} edge={} edge_same={} abs_max={}",
            same,
            filtered,
            edge,
            unchanged,
            jump
        );
        log::info!(
            "R9 phase={} frames={} one={} rel={} bad={} blocked={} move={} out={} tx={} wait={} gap_ms={} ati={} micro={} max_step={}",
            PHASE.load(Relaxed),
            frames,
            one,
            delta,
            invalid,
            blocked,
            moves,
            out,
            sent,
            wait,
            gap,
            ati,
            MICRO.swap(0, Relaxed),
            MAX_STEP.swap(0, Relaxed)
        );
    }
}
const ADDR: u8 = 0x74;
const END: [u8; 3] = [0xee, 0xee, 0];

pub struct Pad<I, R> {
    pub bus: I,
    pub ready: R,
}
impl<I: I2c, R: Wait> Pad<I, R> {
    async fn product(&mut self) -> Result<[u8; 4], ()> {
        let mut id = [0; 4];
        // A sleeping module may NAK the first forced window.
        for retry in 0..3 {
            if self.bus.write_read(ADDR, &[0, 0], &mut id).await.is_ok() {
                break;
            }
            if retry == 2 {
                return Err(());
            }
            Timer::after_micros(200).await;
        }
        Ok(id)
    }

    // Probe only between scans, without consuming gesture or motion registers.
    async fn probe(&mut self) -> Result<(), ()> {
        let id = self.product().await?;
        Sensor::detect(id, [0; 4]).ok_or(())?;
        let mut enabled = [0; 2];
        self.bus.write_read(ADDR, &[6, 0xb7], &mut enabled).await.map_err(|_| ())?;
        if enabled != [3, 3] { return Err(()); }
        self.bus.write(ADDR, &END).await.map_err(|_| ())
    }

    async fn setup(&mut self) -> Result<Sensor, ()> {
        let id = self.product().await?;
        let mut res = [0; 4];
        self.bus
            .write_read(ADDR, &[6, 0x6e], &mut res)
            .await
            .map_err(|_| ())?;
        Sensor::detect(id, res).ok_or(())?;
        for block in SETTINGS {
            self.bus.write(ADDR, block).await.map_err(|_| ())?;
        }
        self.bus
            .write_read(ADDR, &[6, 0x6e], &mut res)
            .await
            .map_err(|_| ())?;
        let sensor = Sensor::detect(id, res).ok_or(())?;
        let mut enabled = [0; 2];
        self.bus
            .write_read(ADDR, &[6, 0xb7], &mut enabled)
            .await
            .map_err(|_| ())?;
        if enabled != [3, 3] {
            log::error!("TPS gesture readback {:?}", enabled);
            return Err(());
        }
        self.bus.write(ADDR, &END).await.map_err(|_| ())?;
        log::info!(
            "TPS hybrid product={} XY={}x{} gesture=03/03",
            id[1],
            sensor.width,
            sensor.height
        );
        Ok(sensor)
    }

    async fn interval(&mut self, ms: u8) -> Result<(), ()> {
        let r = self.bus.write(ADDR, &[5, 0x7e, 0, ms]).await;
        let end = self.bus.write(ADDR, &END).await;
        r.and(end).map_err(|_| ())
    }
    async fn scan(&mut self, bytes: &mut [u8; PACKET]) -> Result<(), ()> {
        self.bus
            .write_read(ADDR, &[0, 0x0c], bytes)
            .await
            .map_err(|_| ())?;
        self.bus.write(ADDR, &END).await.map_err(|_| ())
    }
}

impl<I: I2c, R: Wait> Runnable for Pad<I, R> {
    async fn run(&mut self) -> ! {
        // Key dwell and split backpressure must not normally delay RDY reads.
        // Both futures run cooperatively on this single executor.
        let outputs = Outputs::new();
        embassy_futures::join::join3(self.read_loop(&outputs), watch(), async {
            loop {
                emit(outputs.receive().await).await
            }
        })
        .await
        .0
    }
}
impl<I: I2c, R: Wait> Pad<I, R> {
    async fn read_loop(&mut self, outputs: &Outputs) -> ! {
        let mut logic = Gestures::default();
        loop {
            PHASE.store(0, Relaxed);
            let Ok(mut sensor) = self.setup().await else {
                let _ = self.bus.write(ADDR, &END).await;
                failed();
                log::warn!("TPS setup failed, retry");
                Timer::after_secs(1).await;
                continue;
            };

            // After a reset, require a real scan or independent readback before clearing an error.
            if HEALTH.lock(|h| h.borrow().failures == 0) {
                healthy();
            }
            let mut prior = None;
            let mut packet = [0; PACKET];
            let mut pending = None;
            let mut coast = None;
            let mut velocity: Option<(u64, i16, i16)> = None;
            let mut last = Instant::now().as_millis();
            let mut idle = false;
            let mut active = false;
            let mut prev = rmk::split::pad::params();
            loop {
                let c = rmk::split::pad::params();
                let now = Instant::now().as_millis();
                if prev != c {
                    if idle && prev[12..15] != c[12..15] {
                        let _ = self.interval(25).await;
                        idle = false;
                    }
                    if let Some(out) = logic.cancel() {
                        outputs.send(out).await
                    }
                    if !active {
                        logic = Gestures::default();
                    }
                    pending = None;
                    coast = None;
                    velocity = None;
                    prev = c;
                }
                if pending.is_some_and(|t: u64| now >= t) {
                    pending = None;
                    outputs.send(Output::Click(Action::Right)).await
                }
                if let Some((at, x, y, n)) = coast
                    && now >= at
                {
                    outputs.send(Output::Scroll(x, y)).await;
                    coast = if n > 1 {
                        Some((now + 32, x, y, n - 1))
                    } else {
                        None
                    };
                }
                let timeout = u16::from_le_bytes([c[12], c[13]]) as u64 * 1000;
                // Only time out the GPIO wait. Never cancel a TWIM transaction.
                let wait = if coast.is_some() || pending.is_some() {
                    12
                } else if active {
                    100
                } else {
                    1000
                };
                use embassy_futures::select::{Either, select};
                PHASE.store(1, Relaxed);
                let Either::First(ready) = select(
                    embassy_time::with_timeout(
                        embassy_time::Duration::from_millis(wait),
                        self.ready.wait_for_high(),
                    ),
                    rmk::split::pad::CHANGED.wait(),
                )
                .await
                else {
                    continue;
                };
                if ready.is_err() {
                    if active {
                        STATS[7].fetch_add(1, Relaxed);
                    }
                    let at = Instant::now().as_millis();
                    if HEALTH.lock(|h| h.borrow().needs_probe(at)) {
                        if self.probe().await.is_err() {
                            failed();
                            let _ = self.bus.write(ADDR, &END).await;
                            if let Some(out) = logic.cancel() {
                                outputs.send(out).await;
                            }
                            Timer::after_millis(100).await;
                            break;
                        }
                        healthy();
                    }
                    if !active && !idle && now - last >= timeout {
                        // Slow IQS5xx idle scans only. Preserve the active scan period.
                        idle = self.interval(120 - c[14]).await.is_ok();
                    }
                    continue;
                }
                PHASE.store(2, Relaxed);
                let io_error = ready.unwrap().is_err() || self.scan(&mut packet).await.is_err();
                if io_error || packet[3] & 0x80 != 0 {
                    failed();
                    log::warn!(
                        "TPS reinitialize io_error={} system={:#x}",
                        io_error,
                        packet[3]
                    );
                    if let Some(out) = logic.cancel() {
                        outputs.send(out).await
                    }
                    if io_error {
                        let _ = self.bus.write(ADDR, &END).await;
                    }
                    Timer::after_millis(10).await;
                    break;
                }
                healthy();
                let frame = sensor.decode(&packet);
                let prev: Option<(usize, u16, u16)> = prior.take();
                if packet[5] == 1 && !frame.invalid {
                    if let Some((i, p)) = packet[10..]
                        .chunks_exact(7)
                        .enumerate()
                        .find(|(_, p)| p[4] != 0 || p[5] != 0)
                    {
                        let x = u16::from_be_bytes([p[0], p[1]]);
                        let y = u16::from_be_bytes([p[2], p[3]]);
                        let edge = x as i32 <= sensor.width / 16
                            || y as i32 <= sensor.height / 16
                            || x as i32 >= sensor.width * 15 / 16
                            || y as i32 >= sensor.height * 15 / 16;
                        let dx = frame.relative.0;
                        let dy = frame.relative.1;
                        COMPARE[0].fetch_max(dx.abs().max(dy.abs()) as u32, Relaxed);
                        if edge {
                            DETAIL[2].fetch_add(1, Relaxed);
                        }
                        if let Some((j, a, b)) = prev
                            && i == j
                        {
                            let step = x.abs_diff(a).max(y.abs_diff(b));
                            let diff = (x as i32 - a as i32 - dx)
                                .abs()
                                .max((y as i32 - b as i32 - dy).abs());
                            COMPARE[1].fetch_max(diff as u32, Relaxed);
                            if step >= 24 && dx == 0 && dy == 0 {
                                COMPARE[2].fetch_add(1, Relaxed);
                            }
                            DETAIL[4].fetch_max(step.into(), Relaxed);
                            if step == 0 {
                                DETAIL[0].fetch_add(1, Relaxed);
                                if edge {
                                    DETAIL[3].fetch_add(1, Relaxed);
                                }
                            } else if frame.relative.0 == 0 && frame.relative.1 == 0 {
                                DETAIL[1].fetch_add(1, Relaxed);
                            }
                        }
                        prior = Some((i, x, y));
                    }
                }
                let now = Instant::now().as_millis();
                PHASE.store(3, Relaxed);
                STATS[0].fetch_add(1, Relaxed);
                if packet[3] & 0x78 != 0 {
                    ATI.fetch_add(1, Relaxed);
                }
                if active {
                    STATS[8].fetch_max((now - last) as u32, Relaxed);
                }
                if frame.slots.iter().flatten().count() == 1 {
                    STATS[1].fetch_add(1, Relaxed);
                }
                if frame.relative.0 != 0 || frame.relative.1 != 0 {
                    STATS[2].fetch_add(1, Relaxed);
                }
                if frame.invalid {
                    STATS[3].fetch_add(1, Relaxed);
                    BAD[0].fetch_or((packet[3] & 0xf8) as u32, Relaxed);
                    if packet[4] & 2 != 0 {
                        BAD[1].fetch_add(1, Relaxed);
                    }
                    if packet[4] & 4 != 0 {
                        BAD[2].fetch_add(1, Relaxed);
                    }
                    if frame.slots.iter().flatten().count() != packet[5] as usize {
                        BAD[3].fetch_add(1, Relaxed);
                    }
                    if packet[5] > 0
                        && packet[10..].chunks_exact(7).any(|p| {
                            (p[4] != 0 || p[5] != 0)
                                && (i32::from(u16::from_be_bytes([p[0], p[1]])) > sensor.width
                                    || i32::from(u16::from_be_bytes([p[2], p[3]])) > sensor.height)
                        })
                    {
                        BAD[4].fetch_add(1, Relaxed);
                    }
                }
                let down = frame.slots.iter().any(Option::is_some);
                if down {
                    last = now;
                    coast = None;
                    if idle {
                        let _ = self.interval(25).await;
                        idle = false
                    }
                }
                if frame.invalid {
                    velocity = None;
                    pending = None;
                    coast = None
                }
                if active
                    && !down
                    && c[1] & 1 != 0
                    && let Some((t, x, y)) = velocity.take()
                    && now - t < 75
                {
                    coast = Some((now + 26, x.signum(), y.signum(), 3u8))
                }
                active = down;
                let decision = logic.tuned(now, frame, &c);
                if logic.suppressed() {
                    STATS[4].fetch_add(1, Relaxed);
                }
                if let Some(Output::Move(x, y)) = decision {
                    let step = x.unsigned_abs().max(y.unsigned_abs()) as u32;
                    if step <= 2 {
                        MICRO.fetch_add(1, Relaxed);
                    }
                    MAX_STEP.fetch_max(step, Relaxed);
                    STATS[5].fetch_add(1, Relaxed);
                }
                PHASE.store(4, Relaxed);
                match decision {
                    Some(Output::Click(Action::Right)) if c[1] & 4 != 0 => {
                        if pending.take().is_some() {
                            outputs.send(Output::Shortcut(13)).await
                        } else {
                            pending = Some(now + 300)
                        }
                    }
                    Some(out) => {
                        if let Output::Scroll(x, y) = out {
                            velocity = Some((now, x, y))
                        }
                        outputs.send(out).await
                    }
                    None => {}
                }
            }
        }
    }
}

fn motion(scroll: bool, x: i16, y: i16) {
    if (x, y) == (0, 0) {
        return;
    }
    let axis = |axis, value| AxisEvent {
        typ: AxisValType::Rel,
        axis,
        value,
    };
    let (a, b) = if scroll {
        (Axis::H, Axis::V)
    } else {
        (Axis::X, Axis::Y)
    };
    STATS[6].fetch_add(1, Relaxed);
    publish_event(PointingEvent {
        device_id: 0,
        axes: [axis(a, x), axis(b, y), axis(Axis::Z, 0)],
    });
}
async fn key(a: Action, pressed: bool) {
    publish_event_async(KeyboardEvent {
        source: source(a),
        pressed,
    })
    .await;
}
async fn emit(out: Output) {
    match out {
        Output::Move(x, y) => motion(false, x, y),
        Output::Scroll(x, y) => motion(true, x, y),
        Output::DragStart(x, y) => {
            special(10, true).await;
            motion(false, x, y)
        }
        Output::Release => special(10, false).await,
        Output::Click(a) => {
            log::info!("TPS {:?}", a);
            key(a, true).await;
            Timer::after_millis(if a == Action::Left { 24 } else { 16 }).await;
            key(a, false).await
        }
        Output::Open | Output::Shortcut(_) => {
            let i = if let Output::Shortcut(i) = out { i } else { 9 };
            special(i, true).await;
            Timer::after_millis(18).await;
            special(i, false).await;
        }
    }
}

async fn special(i: u8, pressed: bool) {
    use rmk::{
        event::{KeyboardEventSource, TouchPos},
        types::action::TouchGesture::*,
    };
    publish_event_async(KeyboardEvent {
        source: KeyboardEventSource::Touch(TouchPos {
            id: i / 3,
            gesture: [Tap, TwoFingerTap, ThreeFingerTap][i as usize % 3],
        }),
        pressed,
    })
    .await
}
