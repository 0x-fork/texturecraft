//! Retain the logical button through release, including outside the original viewport.

use super::{Bindings, Mouse, SETTINGS_CAPTURE, button::Button, capture::Capture, route::Route};
use craft_keymap::Mods;
use egui::PointerButton::{Primary, Secondary};
use egui::{Context, Event, Id, RawInput};

#[derive(Default)]
pub(super) struct Routing {
    pressed: [Option<Route>; 3],
    pub active: Option<(Mouse, Button)>,
    // Index by pointer moves since focused widgets may consume key events before dispatch
    pub commands: Vec<(usize, &'static str)>,
}

impl Bindings {
    pub(crate) fn route_buttons(&mut self, ctx: &Context, input: &mut RawInput, blocked: bool) {
        let platform = craft_keymap::egui::platform(ctx);
        let routing = &mut self.routing;
        routing.commands.clear();
        if routing.pressed.iter().all(Option::is_none) {
            routing.active = None;
        }
        if !input.events.iter().any(|event| matches!(event, Event::PointerButton { .. } | Event::WindowFocused(false))) {
            return;
        }
        let mut held = ctx.input(|input| input.keys_down.clone());
        let capture_id = Id::unique(SETTINGS_CAPTURE);
        let recording = blocked && ctx.data(|data| data.get_temp::<Capture>(capture_id)).is_some_and(|capture| capture.accepts_button());
        let mut moves = 0;
        for event in &mut input.events {
            match event {
                Event::PointerMoved(_) => moves += 1,
                Event::Key { key, pressed, .. } => {
                    if *pressed {
                        held.insert(*key);
                    } else {
                        held.remove(key);
                    }
                }
                Event::PointerButton { button, pressed, pos, modifiers } => {
                    let Some(slot) = routing.pressed.get_mut(*button as usize) else { continue };
                    let route = if !*pressed {
                        slot.take()
                    } else {
                        // Native integrations report modifiers as both held keys and modifier flags
                        let mut keys = held.iter().copied().filter(|key| craft_keymap::Key::from_egui(*key).is_some());
                        let mut chord = Button { button: *button, mods: Mods::from_egui(modifiers, platform), key: keys.next() };
                        let single = keys.next().is_none();
                        let route = if recording {
                            ctx.data_mut(|data| data.insert_temp(capture_id.with("button"), (single && chord.fits()).then_some(chord)));
                            Some(Route::Consume)
                        } else if blocked
                            || egui::Popup::is_any_open(ctx)
                            || ctx.memory(|memory| memory.top_modal_layer().is_some())
                            || ![crate::viewport::view_3d_id(), crate::viewport::view_2d_id()].into_iter().any(|id| {
                                ctx.read_response(id).is_some_and(|view| view.interact_rect.contains(*pos) && ctx.layer_id_at(*pos) == Some(view.layer_id))
                            })
                        {
                            None
                        } else if let Some((_, id)) = self.commands.iter().find(|(key, _)| *key == chord && single) {
                            routing.commands.push((moves, *id));
                            Some(Route::Consume)
                        } else {
                            // An unrelated held key (e.g. a temporary brush mode) still allows the normal click
                            let find = |chord| Mouse::ALL.into_iter().find(|action| self.mouse[*action as usize].contains(&chord));
                            let action = single.then(|| find(chord)).flatten().or_else(|| {
                                chord.key = None;
                                find(chord)
                            });
                            routing.active = action.map(|action| (action, chord));
                            action.map(Route::View).or_else(|| {
                                // Keep unassigned primary/secondary buttons from still using the old tool
                                (chord.mods.is_none() && matches!(chord.button, Primary | Secondary)).then_some(Route::Consume)
                            })
                        };
                        *slot = route;
                        route
                    };
                    match route {
                        Some(Route::View(action)) => *button = action.spec(platform).2,
                        Some(Route::Consume) => {
                            *event = Event::PointerMoved(*pos);
                            moves += 1;
                        }
                        None => {}
                    }
                }
                Event::WindowFocused(false) => {
                    routing.pressed.fill(None);
                    routing.active = None;
                    held.clear();
                }
                _ => {}
            }
        }
    }
}
