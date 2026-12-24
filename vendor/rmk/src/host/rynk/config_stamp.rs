//! NXTKB 0x584A v1. Hash the live, editable Rynk snapshot in one synchronous
//! pass. A change from another host or a reboot cannot hide behind a build ID.
//! No flash writes, heap, macro payloads on the wire, or HID/report state.
use super::{KeyboardContext, RynkError};
use postcard::ser_flavors::Flavor;
use serde::Serialize;

// FNV-1a is only a cache validator. Writes must still compare the actual data.
struct Stamp(u64);
impl Flavor for &mut Stamp {
    type Output = ();
    fn try_push(&mut self, byte: u8) -> postcard::Result<()> {
        self.0 = (self.0 ^ byte as u64).wrapping_mul(0x100000001b3);
        Ok(())
    }
    fn finalize(self) -> postcard::Result<()> {
        Ok(())
    }
}
impl Stamp {
    fn add<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), RynkError> {
        postcard::serialize_with_flavor(value, self).map_err(|_| RynkError::StorageFault)
    }
}

pub(super) fn snapshot(ctx: &KeyboardContext<'_>) -> Result<[u8; 12], RynkError> {
    let mut hash = Stamp(0xcbf29ce484222325);
    let (rows, cols, layers) = ctx.keymap_dimensions();
    hash.add(&(
        rows,
        cols,
        layers,
        ctx.num_encoders(),
        ctx.morses_len(),
        crate::MAX_MACROS,
    ))?;
    hash.add(ctx.layout_blob())?;
    hash.add(&(
        ctx.combo_timeout().as_millis(),
        ctx.one_shot_timeout().as_millis(),
        ctx.tap_interval(),
        ctx.tap_capslock_interval(),
        ctx.morse_default_profile(),
        ctx.morse_prior_idle_time().as_millis(),
    ))?;
    for index in 0..rows * cols * layers {
        hash.add(&ctx.get_action_flat(index))?;
    }
    for layer in 0..layers {
        for encoder in 0..ctx.num_encoders() {
            hash.add(&ctx.get_encoder(layer as u8, encoder as u8))?;
        }
    }
    ctx.with_combos(|slots| {
        hash.add(&slots.len())?;
        for slot in slots {
            hash.add(&slot.as_ref().map(|combo| &combo.0))?;
        }
        Ok(())
    })?;
    for index in 0..ctx.morses_len() {
        hash.add(&ctx.get_morse(index as u8))?;
    }
    ctx.keymap.macros(|slots| {
        for index in 0..crate::MAX_MACROS {
            hash.add(slots.slot(index as u8))?;
        }
        Ok(())
    })?;
    let mut reply = *b"NXC1________";
    reply[4..].copy_from_slice(&hash.0.to_le_bytes());
    Ok(reply)
}
