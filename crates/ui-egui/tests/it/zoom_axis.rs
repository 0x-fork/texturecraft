//! Settings > Camera options > Zoom axis picks the drag direction that zooms the 3D view: up and
//! down by default, left and right when it is Horizontal.

use egui::{Event, Modifiers, PointerButton, Pos2, vec2};
use egui_kittest::Harness;
use texturecraft_ui_egui::TextureCraftApp;
use texturecraft_ui_egui::state::ViewLayout;
use texturecraft_ui_egui::zoom_axis::ZoomAxis;

/// The app showing only the 3D view, and a point on it clear of the corner buttons
fn harness() -> (Harness<'static, TextureCraftApp>, Pos2) {
    let session = texturecraft_engine::sample_session(256, 64).unwrap();
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_pixels_per_point(1.0)
        .with_context_setup(texturecraft_ui_egui::framework::install_headless)
        .build_eframe(|cc| TextureCraftApp::new(cc, session));
    h.state_mut().ui.layout = ViewLayout::Only3D;
    h.run_steps(4);
    let from = h.state().viewport_rect.center() + vec2(40.0, 60.0);
    (h, from)
}

/// The camera distance after an Alt+right drag by `by` from `from`
fn distance_after_zoom_drag(h: &mut Harness<'_, TextureCraftApp>, from: Pos2, by: egui::Vec2) -> f32 {
    let modifiers = Modifiers::ALT;
    h.event(Event::ModifiersChanged(modifiers));
    h.hover_at(from);
    h.run_steps(2);
    h.event(Event::PointerButton { pos: from, button: PointerButton::Secondary, pressed: true, modifiers });
    h.run_steps(2);
    for step in 1..=4 {
        h.hover_at(from + by * (step as f32 / 4.0));
        h.run_steps(1);
    }
    h.event(Event::PointerButton { pos: from + by, button: PointerButton::Secondary, pressed: false, modifiers });
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(3);
    h.state().session.camera.distance
}

#[test]
fn the_zoom_axis_picks_the_drag_direction_that_zooms_the_3d_view() {
    let (mut h, from) = harness();
    let start = h.state().session.camera;
    assert_eq!(h.state().ui.prefs.zoom_axis, ZoomAxis::Vertical, "vertical is the default");

    let after_sideways = distance_after_zoom_drag(&mut h, from, vec2(120.0, 0.0));
    assert_eq!(after_sideways, start.distance, "a sideways drag leaves a vertical zoom alone");
    let after_up = distance_after_zoom_drag(&mut h, from, vec2(0.0, -120.0));
    assert!(after_up < start.distance, "up zooms in");

    h.state_mut().session.camera = start;
    h.state_mut().ui.prefs.zoom_axis = ZoomAxis::Horizontal;
    let after_vertical = distance_after_zoom_drag(&mut h, from, vec2(0.0, -120.0));
    assert_eq!(after_vertical, start.distance, "an up and down drag leaves a horizontal zoom alone");
    let after_right = distance_after_zoom_drag(&mut h, from, vec2(120.0, 0.0));
    assert!(after_right < start.distance, "right zooms in");
    let after_left = distance_after_zoom_drag(&mut h, from, vec2(-240.0, 0.0));
    assert!(after_left > after_right, "left zooms out");
}
