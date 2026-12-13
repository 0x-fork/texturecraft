//! The window runtime needs pen contacts for release recovery. Egui itself sees only the pen's pointer events.

use egui::{Context, Event, Plugin, RawInput, TouchId, ViewportId};

/// Winit's Windows touch IDs come from 32-bit pointer IDs. The extra bit preserves the pen's identity while
/// TextureCraft queues input and lets craft-tablet read pressure without stripping these contact events early.
const PEN_BIT: u64 = 1 << 63;

#[derive(Default)]
pub struct PenContacts {
    last_pen: Option<u32>,
}

impl PenContacts {
    /// Marks Windows Ink contacts while the native reader still knows which pointer came from the pen.
    #[cfg(windows)]
    pub fn mark_input(&mut self, raw: &mut RawInput) {
        self.mark(raw, craft_tablet::windows_ink::pen_pointer_id());
    }

    fn mark(&mut self, raw: &mut RawInput, pen: Option<u32>) {
        if raw.viewport_id != ViewportId::ROOT {
            return;
        }
        if let Some(id) = pen.or(self.last_pen) {
            for event in &mut raw.events {
                if let Event::Touch { id: contact, .. } = event
                    && contact.0 == u64::from(id)
                {
                    contact.0 |= PEN_BIT;
                }
            }
        }
        self.last_pen = pen;
    }
}

pub(crate) fn is_pen(id: TouchId) -> bool {
    id.0 & PEN_BIT != 0
}

/// Egui runs plugins in registration order. Remove the marked contacts after the runtime has tracked them,
/// so the pen does not turn on touchscreen UI behavior.
pub(crate) fn install_filter(ctx: &Context) {
    ctx.add_plugin(Filter);
}

struct Filter;

impl Plugin for Filter {
    fn debug_name(&self) -> &'static str {
        "texturecraft.pen_contacts"
    }

    fn input_hook(&mut self, _: &Context, raw: &mut RawInput) {
        raw.events.retain(|event| !matches!(event, Event::Touch { id, .. } if is_pen(*id)));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use craft_host::target::{Caps, Os, ShellInfo};
    use craft_ui::runtime::{
        InstallSpec,
        env::RootEnv,
        frame::{FrameInput, set_input},
    };
    use craft_window::system::{FakeSystem, HeldButtons};
    use egui::{Modifiers, PointerButton, TouchDeviceId, TouchPhase, pos2};

    use super::*;

    #[test]
    fn windows_ink_stays_pressed_until_lift_without_enabling_touchscreen_behavior() {
        let ctx = Context::default();
        let system = Arc::new(FakeSystem::new());
        system.set_buttons_held(Some(HeldButtons::NONE));
        let shell = ShellInfo::default().os(Os::Windows).caps(Caps::native(Os::Windows));
        craft_ui::runtime::install(&ctx, InstallSpec::new(shell, system)).unwrap();
        install_filter(&ctx);

        let pos = pos2(20.0, 20.0);
        let moved = pos2(40.0, 20.0);
        let pen = 7;
        let touch = |id, phase, pos| Event::Touch { device_id: TouchDeviceId(1), id: TouchId(u64::from(id)), phase, pos, force: Some(0.5) };
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        let mut contacts = PenContacts::default();
        let mut frame = |events, current_pen| {
            let mut raw = RawInput { events, ..Default::default() };
            contacts.mark(&mut raw, current_pen);
            raw
        };
        let start = frame(vec![touch(pen, TouchPhase::Start, pos), Event::PointerMoved(pos), button(pos, true)], Some(pen));
        let movement = frame(vec![touch(pen, TouchPhase::Move, moved), Event::PointerMoved(moved)], Some(pen));
        // The driver can report the pen leaving before the queued lift is delivered to the UI.
        let end = frame(vec![touch(pen, TouchPhase::End, moved), button(moved, false), Event::PointerGone], None);
        let idle = frame(vec![], None);
        let finger = frame(vec![touch(pen, TouchPhase::Start, pos)], None);

        let run = |raw| {
            set_input(&ctx, FrameInput::new(RootEnv::default()));
            let mut state = (false, false, false);
            let _ = ctx.run_ui(raw, |ui| {
                state = ui.input(|input| (input.pointer.primary_down(), input.pointer.primary_released(), input.has_touch_screen()));
            });
            state
        };
        run(idle);
        assert_eq!(run(start), (true, false, false));
        assert_eq!(run(movement), (true, false, false));
        assert_eq!(run(end), (false, true, false));
        assert_eq!(run(RawInput { events: vec![Event::PointerMoved(pos), button(pos, true)], ..Default::default() }), (true, false, false));
        assert_eq!(run(RawInput { events: vec![Event::PointerMoved(moved)], ..Default::default() }), (false, true, false));
        assert!(run(finger).2);
    }
}
