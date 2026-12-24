//! Project-local TPS driver. The stock RawTouch API drops the gesture
//! bytes and disables recognition during init. Keep both in the same scan.
use crate::gesture_map::source;
use embassy_sync::{blocking_mutex::raw::NoopRawMutex, channel::Channel};
use embassy_time::{Instant, Timer};
type Outputs = Channel<NoopRawMutex, Output, 8>;
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use embedded_hal_async::{digital::Wait, i2c::I2c};
use nxtkb_gestures::{
    Action, Coast, Gestures, Glide, Output,
    iqs::{PACKET, SETTINGS, SPLIT_FACTOR, Sensor},
};
use rmk::{
    core_traits::Runnable,
    event::{
        Axis, AxisEvent, AxisValType, KeyboardEvent, PointingEvent, publish_event,
        publish_event_async,
    },
};
// Log sensor slots, not rank in the active list. A replacement contact
// must remain visible even when the reported count stays at three.
struct RawSlots<'a>(&'a [u8; PACKET]);
impl core::fmt::Display for RawSlots<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if self.0[5] == 0 {
            return f.write_str("-");
        }
        for (i, p) in self.0[10..].chunks_exact(7).enumerate() {
            let strength = u16::from_be_bytes([p[4], p[5]]);
            if strength != 0 {
                write!(f, "{}:{},{},{},{};", i, u16::from_be_bytes([p[0], p[1]]),
                    u16::from_be_bytes([p[2], p[3]]), strength, p[6])?;
            }
        }
        Ok(())
    }
}
static SCROLL: [AtomicU32; 5] = [const { AtomicU32::new(0) }; 5];
static COMPARE: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static DETAIL: [AtomicU32; 5] = [const { AtomicU32::new(0) }; 5];
static STATS: [AtomicU32; 9] = [const { AtomicU32::new(0) }; 9];
static BAD: [AtomicU32; 5] = [const { AtomicU32::new(0) }; 5];
static MICRO: AtomicU32 = AtomicU32::new(0);
static MAX_STEP: AtomicU32 = AtomicU32::new(0);
static ATI: AtomicU32 = AtomicU32::new(0);
static PHASE: AtomicU32 = AtomicU32::new(0);
// Keep the watchdog independent of TWIM futures, even if a transfer stalls.
use crate::pad_health::{CHECKING, Health};
use core::cell::RefCell;
use embassy_sync::blocking_mutex::Mutex;
static HEALTH: Mutex<rmk::RawMutex, RefCell<Health>> = Mutex::new(RefCell::new(Health {
    failures: 0,
    state: CHECKING,
    last_good: 0,
}));

fn healthy() {
    HEALTH.lock(|h| h.borrow_mut().good(Instant::now().as_millis()));
}
fn failed() {
    HEALTH.lock(|h| h.borrow_mut().fail());
}

// Keep the last setup result for a USB console opened after boot. Never poll
// the IC from watch(), and never confuse a read failure with factor zero.
#[derive(Clone, Copy)]
enum SplitReading {
    Pending,
    ReadError(u8),
    Value(u8, u8),
}
static SPLIT: Mutex<rmk::RawMutex, core::cell::Cell<SplitReading>> =
    Mutex::new(core::cell::Cell::new(SplitReading::Pending));

fn log_split() {
    match SPLIT.lock(|s| s.get()) {
        SplitReading::Pending => log::info!("R41-Swipe split reg=0x066B setup_pending"),
        SplitReading::ReadError(id) => log::warn!("R41-Swipe split reg=0x066B product={} read_error", id),
        SplitReading::Value(id, v) if v != SPLIT_FACTOR => log::warn!(
            "R41-Swipe split reg=0x066B product={} factor={} expected={} mismatch", id, v, SPLIT_FACTOR
        ),
        SplitReading::Value(id, v) => log::info!(
            "R41-Swipe split reg=0x066B product={} factor={} hex=0x{:02X} source=setup verified", id, v, v
        ),
    }
}

#[path = "split_stats.rs"]
mod split_stats;
static TOTALS: Mutex<rmk::RawMutex, core::cell::Cell<split_stats::Totals>> =
    Mutex::new(core::cell::Cell::new(split_stats::Totals::ZERO));

async fn watch() {
    let mut previous = CHECKING;
    let mut last_report = 0;
    let mut split_ticks = 0;
    log::info!("TPS R41-Swipe Finger Split diagnostics");
    loop {
        Timer::after_millis(1000).await;
        if split_ticks == 0 {
            log_split();
            let t = TOTALS.lock(|s| s.get());
            log::info!(
                "R41-Swipe totals triple={} up={} down={} gap80={} rebase60={} merge350={} vertical_assisted={} four_plus={}",
                t.triple, t.up, t.down, t.gap80, t.rebase60, t.merge350, t.vertical_assisted, t.four_plus
            );
        }
        split_ticks = (split_ticks + 1) % 5;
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
        let [pairs, alt, native, h, v] = core::array::from_fn(|i| SCROLL[i].swap(0, Relaxed));
        if pairs > 0 || h > 0 || v > 0 {
            log::info!(
                "R28 scroll pairs={} alt={} chip={} h_ticks={} v_ticks={}",
                pairs,
                alt,
                native,
                h,
                v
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
            "R28 compare rel_max={} diff_max={} abs_only={}",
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
            "R28 phase={} frames={} one={} rel={} bad={} blocked={} move={} out={} tx={} wait={} gap_ms={} ati={} micro={} max_step={}",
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
            match self.bus.write_read(ADDR, &[0, 0], &mut id).await {
                Ok(()) => break,
                Err(e) if retry == 2 => {
                    log::warn!("I2C25 stage=product addr=0x74 reg=0000 retries=2 error={:?}", e);
                    return Err(());
                }
                Err(_) => {}
            }
            Timer::after_micros(200).await;
        }
        Ok(id)
    }

    // Probe only between scans, without consuming gesture or motion registers.
    async fn probe(&mut self) -> Result<(), ()> {
        let id = self.product().await?;
        Sensor::detect(id, [0; 4]).ok_or_else(|| log::warn!("I2C25 stage=probe_id unexpected={:?}",id))?;
        let mut enabled = [0; 2];
        self.bus
            .write_read(ADDR, &[6, 0xb7], &mut enabled)
            .await
            .map_err(|e| log::warn!("I2C25 stage=probe_gesture id={:?} error={:?}", id, e))?;
        if enabled != [3, 3] {
            log::warn!("I2C25 stage=probe_mismatch actual={:?}", enabled);
            return Err(());
        }
        self.bus.write(ADDR, &END).await.map_err(|e| log::warn!("I2C25 stage=probe_end id={:?} error={:?}", id, e))
    }

    async fn setup(&mut self) -> Result<Sensor, ()> {
        SPLIT.lock(|s| s.set(SplitReading::Pending));
        let id = self.product().await?;
        let mut res = [0; 4];
        self.bus
            .write_read(ADDR, &[6, 0x6e], &mut res)
            .await
            .map_err(|e| log::warn!("I2C25 stage=first_resolution id={:?} error={:?}", id, e))?;
        Sensor::detect(id, res).ok_or_else(|| log::warn!("I2C25 stage=detect unexpected_id={:?} res={:?}",id,res))?;
        for block in SETTINGS {
            self.bus.write(ADDR, block).await.map_err(|e| log::warn!("I2C25 stage=settings id={:?} reg={:02x}{:02x} error={:?}",id,block[0],block[1],e))?;
        }
        self.bus
            .write_read(ADDR, &[6, 0x6e], &mut res)
            .await
            .map_err(|e| log::warn!("I2C25 stage=second_resolution id={:?} error={:?}", id, e))?;
        let sensor = Sensor::detect(id, res).ok_or_else(|| log::warn!("I2C25 stage=detect unexpected_id={:?} res={:?}",id,res))?;
        let mut enabled = [0; 2];
        self.bus
            .write_read(ADDR, &[6, 0xb7], &mut enabled)
            .await
            .map_err(|e| log::warn!("I2C25 stage=gesture id={:?} error={:?}", id, e))?;
        if enabled != [3, 3] {
            log::error!("I2C25 stage=gesture_mismatch actual={:?}", enabled);
            return Err(());
        }
        // Verify the split factor written in SETTINGS. Send the address, then
        // read one byte inside the existing setup window. A failed optional
        // diagnostic must not skip END or reject a working sensor.
        let mut factor = [0u8; 1];
        let result = self.bus.write_read(ADDR, &[0x06, 0x6B], &mut factor).await;
        self.bus.write(ADDR, &END).await.map_err(|e| log::warn!("I2C25 stage=end id={:?} error={:?}", id, e))?;
        let reading = match result {
            Ok(()) => SplitReading::Value(id[1], factor[0]),
            Err(e) => {
                log::warn!("R41-Swipe split reg=0x066B error={:?}", e);
                SplitReading::ReadError(id[1])
            }
        };
        SPLIT.lock(|s| s.set(reading));
        log_split();
        log::info!(
            "TPS R41-Swipe-Split15 product={} XY={}x{} gesture=03/03",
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
// Always process a ready sensor scan before emitting a due coast tick.
async fn advance_glide(glide: &mut Option<Glide>, now: u64, touched: bool, outputs: &Outputs) {
    if let Some(g) = glide {
        if let Some(out) = g.poll(now, touched) {
            outputs.send(out).await;
        }
        if g.remaining == 0 {
            *glide = None;
        }
    }
}

impl<I: I2c, R: Wait> Pad<I, R> {
    async fn read_loop(&mut self, outputs: &Outputs) -> ! {
        let mut logic = Gestures::default();
        let mut contact = 0u32;
        loop {
            PHASE.store(0, Relaxed);
            let Ok(mut sensor) = self.setup().await else {
                let _ = self.bus.write(ADDR, &END).await;
                failed();
                log::warn!("I2C25 TPS setup failed, retry");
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
            let mut coast: Option<Glide> = None;
            let mut velocity = Coast::default();
            let mut vertical_ticks = 0u32;
            let mut first_vertical = None;
            let mut last = Instant::now().as_millis();
            let mut idle = false;
            let mut active = false;
            let mut stats = split_stats::Contact::default();
            let mut start = 0;
            let mut trace = false;
            let mut seq = 0u32;
            let mut monitor=crate::touch_trace::Trace::default();
            let mut prev = rmk::split::pad::params();
            loop {
                let c = rmk::split::pad::params();
                let now = Instant::now().as_millis();
                let session=rmk::split::pad_trace::session();
                if session!=monitor.session {
                    if let Some(Output::Release)=logic.cancel() { outputs.send(Output::Release).await; }
                    if !active {logic=Gestures::default();}
                    pending=None;
                    coast=None;
                    velocity=Coast::default();
                    monitor=crate::touch_trace::Trace::default();
                    monitor.session=session;
                }
                if rmk::sleep::usb_awake() {
                    last = now;
                    if idle && self.interval(25).await.is_ok() {
                        idle = false;
                    }
                }
                if prev != c {
                    if active { log::info!("R28 abort id={} reason=config_change", contact); }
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
                    velocity = Coast::default();
                    prev = c;
                }
                if pending.is_some_and(|t: u64| now >= t) {
                    pending = None;
                    outputs.send(Output::Click(Action::Right)).await
                }
                let timeout = u16::from_le_bytes([c[12], c[13]]) as u64 * 1000;
                // Only time out the GPIO wait. Never cancel a TWIM transaction.
                let wait = if pending.is_some() {
                    12
                } else if active {
                    100
                } else {
                    1000
                };
                let wait = coast.as_ref().map_or(wait, |g| wait.min(g.wait_ms(now)));
                let wait = logic.hold_deadline().map_or(wait, |t| wait.min(t.saturating_sub(now).max(1)));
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
                    advance_glide(&mut coast, at, false, outputs).await;
                    if HEALTH.lock(|h| h.borrow().needs_probe(at)) {
                        if self.probe().await.is_err() {
                            log::info!("R28 abort id={} reason=probe", contact);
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
                    if let Some(out) = logic.poll_hold(at) {
                        log::info!("R28 hold timer {:?}",out);
                        if monitor.session!=0 {monitor.hold(at,out,&c)} else {outputs.send(out).await;}
                    }
                    if !rmk::sleep::usb_awake() && !active && !idle && now - last >= timeout {
                        // Slow IQS5xx idle scans only. Preserve the active scan period.
                        idle = self.interval(120 - c[14]).await.is_ok();
                    }
                    continue;
                }
                PHASE.store(2, Relaxed);
                let io_error = ready.unwrap().is_err() || self.scan(&mut packet).await.is_err();
                if io_error || packet[3] & 0x80 != 0 {
                    log::info!("R28 abort id={} reason=io_or_reset", contact);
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
                if packet[5] == 2 {
                    SCROLL[0].fetch_add(1, Relaxed);
                    SCROLL[1].fetch_add(sensor.alternate_axes() as u32, Relaxed);
                    SCROLL[2].fetch_add(frame.scroll as u32, Relaxed);
                }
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
                advance_glide(&mut coast, now, down || frame.invalid, outputs).await;
                if down {
                    last = now;
                    if idle {
                        let _ = self.interval(25).await;
                        idle = false
                    }
                }
                if frame.invalid {
                    velocity = Coast::default();
                    pending = None;
                    coast = None
                }
                if packet[5] > 2 || logic.suppressed() {
                    velocity = Coast::default();
                }
                if active
                    && !down
                    && let Some((x, y, ticks)) = velocity.release(now)
                    && c[1] & 1 != 0
                {
                    coast = Some(Glide::new(now, x, y, ticks))
                }
                if down && !active {
                    contact = contact.wrapping_add(1);
                    start = now;
                    seq = 0;
                    vertical_ticks = 0;
                    first_vertical = None;
                }
                if !trace && (packet[5] >= 2 || frame.slots.iter().flatten().count() >= 2) {
                    trace = true;
                    log::info!("R28 begin id={} range={}x{} alt={} rot={} threshold={}",
                        contact, sensor.width, sensor.height, sensor.alternate_axes(), c[7], c[8]);
                }
                let lifted = active && !down;
                active = down;
                let triple = if lifted { logic.triple_report(now) } else { None };
                let pair = logic.pair_report(now, &frame, &c);
                let report = logic.tap_report(now, &frame, &c);
                let suppressed = logic.suppressed();
                let prior_pair = logic.pair_status();
                let edge = logic.edge_trace();
                // Release clears the recognizer. Keep the immediately preceding
                // reasons for that scan, including cancellation on a quiet timer.
                let before = if trace && !down { Some(logic.diagnostic()) } else { None };
                let decision = logic.tuned(now, frame, &c);
                // Count complete contacts, including APP test mode. Capture the
                // verdict from before release since tuned() resets the tracker.
                stats.observe(packet[5], frame.invalid, logic.rejoin_flags());
                if lifted {
                    let merged = matches!(before, Some((_, _, "merge_recovered", _, _)));
                    let summary = core::mem::take(&mut stats);
                    if summary.triple || summary.four_plus {
                        TOTALS.lock(|s| {
                            let mut totals = s.get();
                            totals.record(summary, merged, decision);
                            s.set(totals);
                        });
                        log::info!(
                            "R41-Swipe contact={} gap80={} rebase60={} merge350={} four_plus={} decision={:?}",
                            contact, summary.gap80, summary.rebase60, merged && split_stats::vertical(decision),
                            summary.four_plus, decision
                        );
                    }
                }
                if monitor.session!=0 {
                    let reason=crate::touch_trace::rejection(pair.map(|r|r.reason),report.map(|r|r.reason),suppressed);
                    let reason = match before {
                        Some((_, _, "slot_change" | "broken_contact" | "gap_timeout" | "gap_jump", _, _)) => 27,
                        Some((_, _, "incoherent", _, _)) => 28,
                        Some((_, _, "below_threshold" | "no_motion", _, _)) => 29,
                        Some((_, _, "diagonal", _, _)) => 30,
                        Some((_, _, "too_close", _, _)) => 31,
                        Some(("third_slot_change" | "pair_slot_change", _, _, _, _)) => 27,
                        Some(("extra_fingers", _, _, _, _)) => 32,
                        _ => reason,
                    };
                    monitor.scroll_source(logic.horizontal_from_positions(), logic.vertical_from_positions(),
                        edge.is_some_and(|e| matches!(e.verdict, "short" | "lift")));
                    monitor.observe(now,frame,decision,reason,&c);
                }
                if packet[5] == 2 {
                    let sign = if c[0] & 64 != 0 { 1 } else { -1 };
                    velocity.brake(logic.vertical_rate() * sign);
                }
                if let Some(Output::Scroll(_, v)) = decision && v != 0 {
                    first_vertical.get_or_insert((now.saturating_sub(start), logic.vertical_from_positions()));
                    vertical_ticks += v.unsigned_abs() as u32;
                }
                if trace {
                    seq += 1;
                    let (stop, hold, swipe, ok, bad) = before.unwrap_or_else(|| logic.diagnostic());
                    log::info!("R28 raw id={} seq={} dt={} n={} flags={:02x}/{:02x} invalid={} xy={} hold={} swipe={} stop={}",
                        contact, seq, now.saturating_sub(start), packet[5], packet[2], packet[4],
                        u8::from(frame.invalid), RawSlots(&packet), hold, swipe,
                        if stop.is_empty() { "-" } else { stop });
                    if !down {
                        log::info!("R28 end id={} scans={} coherent={} incoherent={} hold={} swipe={} release={:?}",
                            contact, seq, ok, bad, hold, swipe, decision);
                        log::info!("R28 scroll id={} first_ms={:?} positions={} v_ticks={} inertia_planned={}",
                            contact, first_vertical.map(|v| v.0), first_vertical.is_some_and(|v| v.1),
                            vertical_ticks, coast.as_ref().map_or(0, Glide::vertical_ticks));
                        trace = false;
                    }
                }
                if let Some(e) = edge.filter(|_| lifted || (!suppressed && logic.suppressed())) {
                    log::info!("E25 {} start_x={:?} dx={:?} dy={} ms={} width={} rot={} early={:?} out={:?}",
                        e.verdict, e.start_x, e.dx, e.dy, e.ms, c[11], c[7], e.early, decision);
                }
                if let Some((mode, landing)) = prior_pair
                    && logic.triple_peaks().is_some()
                {
                    log::info!("R28 pair->triple from={} landing_ms={:?}", mode, landing);
                }
                if let Some((peak, duration, quiet, hold)) = triple {
                    log::info!(
                        "R28 triple peak_x={} peak_y={} threshold={} ms={} quiet_ms={} hold_before_lift={} output={:?}",
                        peak.0,
                        peak.1,
                        c[8],
                        duration,
                        quiet,
                        hold,
                        decision
                    );
                }
                if let Some(r) = report.filter(|_| pair.is_none()) {
                    let t = r.trace;
                    log::info!(
                        "T11 {:?} ms={} n={} chip={} motion={} r2={} limit={} strength={} area={} sens={} max_ms={}",
                        r.reason,
                        r.duration,
                        t.samples,
                        t.chip,
                        t.motion,
                        t.radius_sq,
                        r.radius,
                        t.strength,
                        t.area,
                        c[5],
                        u16::from_le_bytes([c[9], c[10]])
                    );
                } else if !suppressed && logic.suppressed() {
                    log::info!(
                        "R28 cancelled invalid={} fingers={} status={:#x} pair={:?}",
                        frame.invalid,
                        packet[5],
                        packet[4],
                        prior_pair
                    );
                }
                if let Some(r) = pair {
                    log::info!(
                        "Pair {:?} ms={} r2={} limit={} chip={} frames={} spikes={} extra={} rel={} output={:?}",
                        r.reason,
                        r.duration,
                        r.radius_sq,
                        r.radius,
                        r.chip,
                        r.pair_frames,
                        r.excursions,
                        r.extra_frames,
                        r.relative,
                        decision
                    );
                }
                if pair.is_none() && report.is_none() && (lifted || (!down && frame.tap)) {
                    log::info!(
                        "T11 unclassified lift={} chip={} invalid={} blocked={} fingers={} status={:#x} output={}",
                        lifted,
                        frame.tap,
                        frame.invalid,
                        suppressed,
                        packet[5],
                        packet[4],
                        decision.is_some()
                    );
                }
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
                if monitor.session!=0 {continue}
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
                            SCROLL[3].fetch_add(x.unsigned_abs() as u32, Relaxed);
                            SCROLL[4].fetch_add(y.unsigned_abs() as u32, Relaxed);
                            velocity.observe(now, x, y)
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
    if rmk::split::pad_trace::session()!=0 && !matches!(out,Output::Release){return}
    match out {
        Output::Click(Action::Lookup) => log::info!("R28 two-hold"),
        Output::Click(Action::ThreeHold) => log::info!("R28 three-hold"),
        _ => {}
    }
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
            key(a, false).await;
            if matches!(a, Action::ThreeHold | Action::Up | Action::Down) {
                log::info!("R28 submitted {:?}", a);
            }
        }
        Output::Shortcut(i) => {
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
