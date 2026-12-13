//! An open dialog holds the input: the menus, panels and shortcuts behind it wait for its answer (#1018).

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texturecraft_ui_egui::TextureCraftApp;

fn harness() -> Harness<'static, TextureCraftApp> {
    let session = texturecraft_engine::sample_session(256, 64).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 960.0))
        .with_context_setup(texturecraft_ui_egui::framework::install_headless)
        .build_eframe(|cc| TextureCraftApp::new(cc, session));

    // A first run would speak the system's language
    h.state_mut().ui.prefs.language = "en".into();
    h.run_steps(4);
    h
}

fn project_name(h: &Harness<'_, TextureCraftApp>) -> String {
    h.state().session.doc.project.name.clone()
}

/// An undo step that the test can watch: the project's name
fn rename(h: &mut Harness<'_, TextureCraftApp>) -> String {
    let before = project_name(h);
    assert!(h.state_mut().run("project.rename", json!({"name": format!("{before} renamed")})).is_some());
    h.run_steps(2);
    before
}

fn file_menu_opens(h: &mut Harness<'_, TextureCraftApp>) -> bool {
    h.get_by_label("File").click();
    h.run_steps(3);
    let open = h.query_by_label("Recent Projects").is_some();
    if open {
        h.key_press(Key::Escape);
        h.run_steps(2);
    }
    open
}

#[test]
fn a_dialog_keeps_clicks_and_shortcuts_from_the_interface_behind_it() {
    let mut h = harness();
    let before = rename(&mut h);
    let renamed = project_name(&h);

    h.state_mut().ui.windows.about = true;
    h.run_steps(3);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run_steps(2);
    assert_eq!(project_name(&h), renamed, "Undo waits behind the dialog");
    assert!(!file_menu_opens(&mut h), "the menu bar behind the dialog takes no click");

    h.state_mut().ui.windows.about = false;
    h.run_steps(3);
    assert!(file_menu_opens(&mut h), "the menu bar answers again once the dialog closed");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run_steps(2);
    assert_eq!(project_name(&h), before, "and so does Undo");
}

#[test]
fn the_dialogs_own_buttons_still_answer_it() {
    let mut h = harness();
    h.state_mut().ui.windows.confirm_reset_ui = true;
    h.run_steps(3);
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    assert!(!h.state().ui.windows.confirm_reset_ui, "Cancel closed the question");
    assert!(file_menu_opens(&mut h), "and the interface answers again");
}

#[test]
fn the_brush_size_keys_wait_behind_a_dialog() {
    let mut h = harness();
    h.state_mut().ui.mode = texturecraft_ui_egui::state::Mode::Painting;
    let size = h.state().session.tool.brush.size;

    h.state_mut().ui.windows.about = true;
    h.run_steps(3);
    h.key_press(Key::CloseBracket);
    h.run_steps(2);
    assert_eq!(h.state().session.tool.brush.size, size, "] waits behind the dialog");

    h.state_mut().ui.windows.about = false;
    h.run_steps(3);
    h.key_press(Key::CloseBracket);
    h.run_steps(2);
    assert!(h.state().session.tool.brush.size > size, "] grows the brush once the dialog closed");
}

#[test]
fn a_dialog_under_another_one_leaves_its_keys_to_the_one_on_top() {
    let mut h = harness();
    h.state_mut().ui.windows.confirm_reset_ui = true;
    h.run_steps(3);
    h.state_mut().ui.windows.about = true;
    h.run_steps(3);

    for key in [Key::Enter, Key::Escape] {
        h.key_press(key);
        h.run_steps(2);
        assert!(h.state().ui.windows.confirm_reset_ui, "{key:?} does not answer the Reset UI question under About");
    }

    h.state_mut().ui.windows.about = false;
    h.run_steps(3);
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(!h.state().ui.windows.confirm_reset_ui, "Escape answers it once it is on top again");
}
