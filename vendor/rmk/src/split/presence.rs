use super::{taps::Taps, update};
use core::cell::{Cell, RefCell};
use embassy_sync::blocking_mutex::Mutex;
use embassy_time::Instant;
use rmk_types::protocol::rynk::{Cmd, RynkError};

type Shared<T> = Mutex<crate::RawMutex, T>;
static TAPS: Shared<RefCell<Taps>> = Mutex::new(RefCell::new(Taps::new()));
static USB: Shared<Cell<Option<(Instant, [u8; 8])>>> = Mutex::new(Cell::new(None));
pub const USB_PREFIX: [u8; 3] = [0x51, 0x35, 1];

pub fn edge(row: usize, col: usize, pressed: bool) -> bool {
    TAPS.lock(|state| {
        state
            .borrow_mut()
            .edge(row == 0 && col == 0, pressed, Instant::now().as_millis())
    })
}

pub fn take_usb(bytes: &[u8]) -> bool {
    USB.lock(|slot| {
        if slot
            .get()
            .is_some_and(|(start, key)| start.elapsed().as_secs() < 660 && key == bytes)
        {
            slot.set(None);
            return true;
        }
        false
    })
}

pub fn accept_peer(packet: &[u8; 16]) -> bool {
    if !update::is_verified() || packet[..3] != USB_PREFIX {
        return false;
    }
    let mut key = [0; 8];
    key.copy_from_slice(&packet[3..11]);
    USB.lock(|slot| slot.set(Some((Instant::now(), key))));
    true
}

#[derive(Default)]
pub struct Gate {
    pending: Cell<Option<(u32, [u8; 10])>>,
    grant: Cell<Option<(u8, u8, Instant)>>,
}

impl Gate {
    pub fn close(&self) {
        if let Some((owner, _)) = self.pending.take() {
            TAPS.lock(|state| state.borrow_mut().cancel(owner));
        }
        self.grant.set(None);
    }

    pub async fn poll(&self, request: [u8; 10]) -> Result<u8, RynkError> {
        let scope = request[0];
        let arg = request[1];
        if !matches!(
            (scope, arg),
            (1, 1..=255) | (2, 0) | (3, 0..=4) | (4, 0) | (5, 0..=3) | (6, 0..=4)
        ) {
            return Err(RynkError::Invalid);
        }
        let now = Instant::now().as_millis();
        let owner = match self.pending.get() {
            Some((owner, old)) if old == request => owner,
            _ => {
                self.close();
                let owner = TAPS
                    .lock(|state| state.borrow_mut().start(now))
                    .ok_or(RynkError::Busy)?;
                self.pending.set(Some((owner, request)));
                owner
            }
        };
        let count = TAPS
            .lock(|state| state.borrow_mut().poll(owner, now))
            .ok_or(RynkError::Locked)?;
        if count != 5 {
            return Ok(count);
        }
        self.close();
        if scope == 5 {
            let mut key = [0; 8];
            key.copy_from_slice(&request[2..]);
            if key == [0; 8] {
                return Err(RynkError::Invalid);
            }
            if arg & 2 != 0 {
                if !update::is_verified() {
                    return Err(RynkError::NotReady);
                }
                let mut packet = [0; 16];
                packet[..3].copy_from_slice(&USB_PREFIX);
                packet[3..11].copy_from_slice(&key);
                update::remote(packet, false).await?;
            }
            if arg & 1 != 0 {
                USB.lock(|slot| slot.set(Some((Instant::now(), key))));
            }
        } else {
            self.grant.set(Some((scope, arg, Instant::now())));
        }
        Ok(5)
    }

    pub fn permits(&self, cmd: Cmd, slot: Option<u8>) -> bool {
        let Some((scope, arg, start)) = self.grant.get() else {
            return false;
        };
        if start.elapsed().as_secs() >= 15 {
            self.close();
            return false;
        }
        let next = match (scope, cmd) {
            (1, Cmd::SetMacro) => (arg > 1).then_some((scope, arg - 1, start)),
            (2, Cmd::GetMatrixState) => Some((scope, arg, Instant::now())),
            (3, Cmd::ClearBleProfile) | (6, Cmd::DisconnectBleProfile) if slot == Some(arg) => None,
            (4, Cmd::StorageReset) => None,
            _ => return false,
        };
        self.grant.set(next);
        true
    }
}

impl Drop for Gate {
    fn drop(&mut self) {
        self.close();
    }
}
