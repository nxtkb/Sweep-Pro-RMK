//! Release a touch action even when its release packet never reaches the
//! central. Only the pad's actions are tracked, never physical key events.
use embassy_futures::select::{Either, select};
use rmk::{
    core_traits::Runnable,
    event::{
        EventSubscriber, KeyboardEvent, KeyboardEventSource, PeripheralConnectedEvent,
        SubscribableEvent, publish_event,
    },
};
pub struct GestureGuard;
impl Runnable for GestureGuard {
    async fn run(&mut self) -> ! {
        let mut keys = KeyboardEvent::subscriber();
        let mut links = PeripheralConnectedEvent::subscriber();
        // On the right a single output task serializes clicks and drags.
        let mut held = None;
        loop {
            match select(keys.next_event(), links.next_event()).await {
                Either::First(event) if event.pressed && matches!(event.source,
                    KeyboardEventSource::Key(pos) if pos.row == 3 && pos.col == 7) => {
                    crate::ink::advance();
                }
                Either::First(k) if k.pressed && matches!(k.source, KeyboardEventSource::Key(_)) => {
                    crate::ink::record_key();
                }
                Either::First(k) if matches!(k.source, KeyboardEventSource::Touch(_)) => {
                    if k.pressed {
                        held = Some(k.source)
                    } else if held == Some(k.source) {
                        held = None
                    }
                }
                Either::Second(link) if link.id == 0 && !link.connected => {
                    if let Some(source) = held.take() {
                        publish_event(KeyboardEvent {
                            source,
                            pressed: false,
                        });
                        log::warn!("TPS release on split disconnect");
                    }
                }
                _ => {}
            }
        }
    }
}
