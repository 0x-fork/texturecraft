//! The window runtime needs pen contacts for release recovery. Egui itself sees only the pen's pointer events.

use egui::{Context, Event, Plugin, PointerButton, Pos2, RawInput, TouchDeviceId, TouchId, TouchPhase, ViewportId};

/// Winit's Windows touch IDs come from 32-bit pointer IDs. The extra bit preserves the pen's identity while
/// TextureCraft queues input and lets craft-tablet read pressure without stripping these contact events early.
const PEN_BIT: u64 = 1 << 63;

#[derive(Default)]
pub struct PenContacts {
    last_pen: Option<u32>,
    last_contact: Option<(TouchDeviceId, TouchId, Pos2)>,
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

        let mut focused = raw.focused && raw.viewports.get(&ViewportId::ROOT).and_then(|viewport| viewport.focused) != Some(false);
        let mut index = 0;
        while index < raw.events.len() {
            let event = &mut raw.events[index];
            index += 1;
            if let Some(id) = pen.or(self.last_pen)
                && let Event::Touch { id: contact, .. } = event
                && contact.0 == u64::from(id)
            {
                contact.0 |= PEN_BIT;
            }

            match event {
                Event::WindowFocused(gained) => {
                    focused = *gained;
                    if !focused {
                        // A new stroke can start after focus returns in this same batch
                        self.last_pen = None;
                        if let Some(cancel) = self.cancel_contact() {
                            raw.events.insert(index, cancel);
                            index += 1;
                        }
                    }
                }
                Event::Touch { device_id, id, pos, phase: TouchPhase::Start, .. } if is_pen(*id) => {
                    self.last_contact = Some((*device_id, *id, *pos));
                }
                Event::Touch { id, pos, phase: TouchPhase::Move, .. } => {
                    if let Some((_, active, last_pos)) = &mut self.last_contact
                        && *active == *id
                    {
                        *last_pos = *pos;
                    }
                }
                Event::Touch { id, phase: TouchPhase::End | TouchPhase::Cancel, .. } if is_pen(*id) => self.last_contact = None,
                Event::PointerButton { button: PointerButton::Primary, pressed: false, .. } => self.last_contact = None,
                _ => {}
            }
        }

        // A focus snapshot can be the only indication that the window lost focus
        self.last_pen = if focused { pen } else { None };
        if !focused && let Some(cancel) = self.cancel_contact() {
            raw.events.push(cancel);
        }
    }

    fn cancel_contact(&mut self) -> Option<Event> {
        let (device_id, id, pos) = self.last_contact.take()?;
        Some(Event::Touch { device_id, id, phase: TouchPhase::Cancel, pos, force: None })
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

    fn windows_input() -> impl Fn(RawInput) -> (bool, bool, bool) {
        let ctx = Context::default();
        let system = Arc::new(FakeSystem::new());
        system.set_buttons_held(Some(HeldButtons::NONE));
        let shell = ShellInfo::default().os(Os::Windows).caps(Caps::native(Os::Windows));
        craft_ui::runtime::install(&ctx, InstallSpec::new(shell, system)).unwrap();
        install_filter(&ctx);

        move |raw| {
            set_input(&ctx, FrameInput::new(RootEnv::default()));
            let mut state = (false, false, false);
            let _ = ctx.run_ui(raw, |ui| {
                state = ui.input(|input| (input.pointer.primary_down(), input.pointer.primary_released(), input.has_touch_screen()));
            });
            state
        }
    }

    #[test]
    fn refocus_before_pen_down_in_one_frame_keeps_the_new_stroke_pressed() {
        let run = windows_input();
        let mut contacts = PenContacts::default();
        let pos = pos2(20.0, 20.0);
        let moved = pos2(40.0, 20.0);
        let pen = 7;
        let touch = |phase, pos| Event::Touch { device_id: TouchDeviceId(1), id: TouchId(pen.into()), phase, pos, force: Some(0.5) };
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        let mut frame = |events| {
            let mut raw = RawInput { events, ..Default::default() };
            contacts.mark(&mut raw, Some(pen));
            run(raw)
        };
        frame(vec![]);

        let press = vec![Event::WindowFocused(false), Event::WindowFocused(true), touch(TouchPhase::Start, pos), Event::PointerMoved(pos), button(pos, true)];
        assert_eq!(frame(press), (true, false, false));
        assert_eq!(frame(vec![touch(TouchPhase::Move, moved), Event::PointerMoved(moved)]), (true, false, false));
        assert_eq!(frame(vec![touch(TouchPhase::End, moved), button(moved, false)]), (false, true, false));
    }

    #[test]
    fn focus_loss_ends_pen_contact_and_allows_new_strokes() {
        for focus_signal in 0..3 {
            let input = windows_input();

            let pos = pos2(20.0, 20.0);
            let pen = 7;
            let touch = Event::Touch { device_id: TouchDeviceId(1), id: TouchId(pen.into()), phase: TouchPhase::Start, pos, force: Some(0.5) };
            let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            let mut contacts = PenContacts::default();
            let mut run = |mut raw: RawInput, current_pen| {
                contacts.mark(&mut raw, current_pen);
                input(raw)
            };
            run(RawInput::default(), None);
            assert!(run(RawInput { events: vec![touch.clone(), Event::PointerMoved(pos), button(true)], ..Default::default() }, Some(pen)).0);

            // The release can be lost when another window takes focus
            let mut lost_focus = RawInput::default();
            match focus_signal {
                0 => lost_focus.focused = false,
                1 => lost_focus.viewports.get_mut(&ViewportId::ROOT).unwrap().focused = Some(false),
                _ => lost_focus.events.push(Event::WindowFocused(false)),
            }
            assert_eq!(run(lost_focus, None), (false, true, false), "focus signal {focus_signal}");
            assert!(!run(RawInput { events: vec![Event::PointerMoved(pos)], ..Default::default() }, None).0);

            // A new pen stroke and mouse release recovery must both remain usable
            assert!(run(RawInput { events: vec![touch, Event::PointerMoved(pos), button(true)], ..Default::default() }, Some(pen)).0);
            assert!(run(RawInput { events: vec![button(false)], ..Default::default() }, None).1);
            assert!(run(RawInput { events: vec![button(true)], ..Default::default() }, None).0);
            assert!(run(RawInput::default(), None).1);
        }
    }

    #[test]
    fn windows_ink_stays_pressed_until_lift_without_enabling_touchscreen_behavior() {
        let run = windows_input();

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

        run(idle);
        assert_eq!(run(start), (true, false, false));
        assert_eq!(run(movement), (true, false, false));
        assert_eq!(run(end), (false, true, false));
        assert_eq!(run(RawInput { events: vec![Event::PointerMoved(pos), button(pos, true)], ..Default::default() }), (true, false, false));
        assert_eq!(run(RawInput { events: vec![Event::PointerMoved(moved)], ..Default::default() }), (false, true, false));
        assert!(run(finger).2);
    }
}
