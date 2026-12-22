// Sweep Pro central. Only the physical input path changes the session.
// Replaying a key from the Morse buffer is not a new press.
use super::{KeyMap, KeyMapInner, sweep_policy::Settings};
use crate::event::{KeyboardEvent, KeyboardEventSource};
use crate::split::pad;
use rmk_types::{
    action::{Action as A, KeyAction as K},
    keycode::{HidKeyCode as H, KeyCode::Hid},
};

impl KeyMapInner<'_> {
    pub(super) fn sweep_base(&self) -> bool {
        self.num_layer >= 7
            && self.behavior.default_layer < 2
            && !self.layer_state[2..6].iter().any(|&v| v)
            && !self.layer_state[7..].iter().any(|&v| v)
    }
    fn sync_sweep(&mut self) {
        if self.sweep.active != self.layer_state[6] {
            if self.sweep.active {
                self.activate_layer(6);
            } else {
                self.deactivate_layer(6);
            }
        }
    }
}
impl KeyMap<'_> {
    pub(crate) fn sweep_settings(&self) -> Settings {
        Settings::decode(pad::get()[47])
    }
    pub(crate) fn sweep_update(&self, now: u64, motion: bool) -> bool {
        let mut m = self.inner.borrow_mut();
        if m.num_layer < 7 || (!m.sweep.active && m.layer_state[6]) {
            return false;
        }
        let base = m.sweep_base() && (!m.sweep.active || m.layer_state[6]);
        m.sweep.update(self.sweep_settings(), now, base, motion);
        m.sync_sweep();
        m.sweep.active
    }
    pub(crate) fn sweep_key(&self, e: KeyboardEvent, now: u64) {
        let KeyboardEventSource::Key(pos) = e.source else {
            return;
        };
        let mut m = self.inner.borrow_mut();
        if m.num_layer < 7
            || m.behavior.auto_mouse_layer.is_empty()
            || pos.row >= 4
            || pos.col >= 10
        {
            return;
        }
        let f = pos.row == 1 && pos.col == 3;
        let bit = 1u64 << (10 * pos.row + pos.col);
        if !e.pressed {
            m.sweep.release(now, bit);
            if f {
                m.sweep.f_down = false;
            }
            return;
        }
        if f {
            m.sweep_f = None;
        }
        if m.sweep.active {
            let mut s = self.sweep_settings();
            let base = m.sweep_base() && m.layer_state[6];
            m.sweep.update(s, now, base, false);
            let upper = m.get_action_at(e.source, 6);
            let os = if m.layer_state[1] || m.behavior.default_layer == 1 {
                1
            } else {
                0
            };
            let base_key = m.get_action_at(e.source, os);
            let resolved = if upper == K::Transparent {
                base_key
            } else {
                upper
            };
            let modifier = matches!(resolved, K::Single(A::Modifier(_) | A::OneShotModifier(_)))
                || matches!(resolved,K::Single(A::Key(Hid(k))) if k.is_modifier());
            // An explicit L6 remap (including No) must reach the resolver.
            // Only typing through transparent bindings exits before lookup.
            s.typing_exit &= upper == K::Transparent;
            m.sweep.press(s, now, bit, pad::mouse(resolved), modifier);
            if m.sweep.active
                && f
                // Keep the host modifier on F for either the new or saved legacy click.
                && let K::TapHold(A::Key(Hid(button @ (H::MouseBtn1 | H::MouseBtn2))), A::Key(Hid(H::LGui)), 2) = upper
            {
                let hold = match base_key {
                    K::TapHold(_, A::Key(Hid(k)), _) if k.is_modifier() => k,
                    _ if os == 1 => H::LCtrl,
                    _ => H::LGui,
                };
                m.sweep_f = Some(K::TapHold(A::Key(Hid(button)), A::Key(Hid(hold)), 2));
            }
            m.sync_sweep();
        }
        if f {
            m.sweep.f_down = m.sweep_f.is_some()
                || !m.sweep.active
                || m.get_action_at(e.source, 6) == K::Transparent;
        }
    }
}
