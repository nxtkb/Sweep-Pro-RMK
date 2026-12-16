//! Project-local TPS driver. The stock RawTouch API drops the gesture
//! bytes and disables recognition during init. Keep both in the same scan.
use crate::gesture_map::source;
use embassy_sync::{blocking_mutex::raw::NoopRawMutex, channel::Channel};
use embassy_time::{Instant, Timer};
type Outputs = Channel<NoopRawMutex, Output, 8>;
use embedded_hal_async::{
    digital::Wait,
    i2c::{I2c, Operation},
};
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
const ADDR: u8 = 0x74;
const END: [u8; 3] = [0xee, 0xee, 0];

pub struct Pad<I, R> {
    pub bus: I,
    pub ready: R,
}
impl<I: I2c, R: Wait> Pad<I, R> {
    async fn setup(&mut self) -> Result<Sensor, ()> {
        let mut id = [0; 4];
        let mut res = [0; 4];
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
        self.bus
            .write_read(ADDR, &[6, 0x6e], &mut res)
            .await
            .map_err(|_| ())?;
        let sensor = Sensor::detect(id, res).ok_or(())?;
        for block in SETTINGS {
            self.bus.write(ADDR, block).await.map_err(|_| ())?;
        }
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

    async fn scan(&mut self, bytes: &mut [u8; PACKET]) -> Result<(), ()> {
        self.ready.wait_for_high().await.map_err(|_| ())?;
        self.bus
            .transaction(
                ADDR,
                &mut [
                    Operation::Write(&[0, 0x0c]),
                    Operation::Read(bytes),
                    Operation::Write(&END),
                ],
            )
            .await
            .map_err(|_| ())
    }
}

impl<I: I2c, R: Wait> Runnable for Pad<I, R> {
    async fn run(&mut self) -> ! {
        // Key dwell and split backpressure must not normally delay RDY reads.
        // Both futures run cooperatively on this single executor.
        let outputs = Outputs::new();
        embassy_futures::join::join(self.read_loop(&outputs), async {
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
        let mut extension = ();
        let mut logic = Gestures::default();
        loop {
            let Ok(mut sensor) = self.setup().await else {
                let _ = self.bus.write(ADDR, &END).await;
                log::warn!("TPS setup failed, retry");
                Timer::after_secs(1).await;
                continue;
            };
            let mut packet = [0; PACKET];
            loop {
                let io_error = self.scan(&mut packet).await.is_err();
                if io_error || packet[3] & 0x80 != 0 {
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
                let frame = sensor.decode(&packet);
                if let Some(out) = logic.process(Instant::now().as_millis(), frame, &mut extension)
                {
                    outputs.send(out).await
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
            key(Action::Left, true).await;
            motion(false, x, y)
        }
        Output::Release => key(Action::Left, false).await,
        Output::Click(a) => {
            log::info!("TPS {:?}", a);
            key(a, true).await;
            Timer::after_millis(if a == Action::Left { 24 } else { 16 }).await;
            key(a, false).await
        }
        Output::Open => log::info!("TPS 3F open (diagnostic only)"),
    }
}
