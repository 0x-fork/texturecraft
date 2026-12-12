//! After a run that did not quit normally, the app offers what it autosaved. This is a test binary of its own because
//! it points the process's data folder at a temporary one

#![cfg(not(target_arch = "wasm32"))]

use std::path::{Path, PathBuf};

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use texturecraft_engine::autosave_cmds::record_origin;
use texturecraft_engine::geom::primitives;
use texturecraft_engine::session_marker::SessionMarker;
use texturecraft_engine::{Session, execute};
use texturecraft_ui_egui::TextureCraftApp;

fn project(name: &str) -> Session {
    Session::new_project(name, primitives::cube(1.0), "builtin:cube", None, 128).unwrap()
}

/// An app that has looked for interrupted runs, as the desktop app does at startup
fn start() -> Harness<'static, TextureCraftApp> {
    let mut harness = Harness::builder()
        .with_context_setup(texturecraft_ui_egui::framework::install_headless)
        .build_eframe(|cc| TextureCraftApp::new(cc, Session::closed().unwrap()));

    // The buttons are found by their English names, whatever the system's language
    harness.state_mut().ui.prefs.language = "en".into();
    harness.step();
    harness.state_mut().watch_sessions();
    harness.run_steps(3);
    harness
}

fn press(harness: &mut Harness<'_, TextureCraftApp>, name: &str) {
    harness.get_by_label(name).click();
    harness.run_steps(3);
}

fn offers(harness: &Harness<'_, TextureCraftApp>, name: &str) -> bool {
    harness.query_by_label(&format!("Recover: {name}")).is_some()
}

/// The copy a run that ended unexpectedly left in `folder`
fn left_behind(folder: &Path, name: &str, run: &str) -> PathBuf {
    let copy = folder.join(format!("{name}-copy-0123456789abcdef.tcraft"));
    execute(&mut project(name), "file.saveCopy", &serde_json::json!({ "path": copy })).unwrap();
    record_origin(&copy, None, Some(run)).unwrap();
    copy
}

#[test]
fn an_interrupted_runs_copies_are_offered_until_answered() {
    let data = tempfile::tempdir().unwrap();
    texturecraft_ui_egui::set_data_root(data.path().to_path_buf());
    let folder = data.path().join("autosave");

    let crashed = SessionMarker::start(&folder).unwrap();
    let kept = left_behind(&folder, "kept", crashed.id());
    let unwanted = left_behind(&folder, "unwanted", crashed.id());
    drop(crashed);
    let quit = SessionMarker::start(&folder).unwrap();
    left_behind(&folder, "quit", quit.id());
    quit.retire().unwrap();

    let mut first = start();
    assert!(offers(&first, "kept") && offers(&first, "unwanted"));
    assert!(!offers(&first, "quit"), "a run that quit normally left nothing to recover");

    first.state_mut().session.switch_to(project("active"));
    first.state_mut().ui.windows.export = true;
    first.state_mut().ui.export.ask = Some(texturecraft_ui_egui::export_templates::Ask::Delete("draft".into()));
    first.run_steps(3);
    assert!(first.state().ui.export.ask.is_some());

    let focused = first.ctx.memory(|memory| memory.focused());
    if let Some(focused) = focused {
        first.ctx.memory_mut(|memory| memory.surrender_focus(focused));
    }

    first.key_press(egui::Key::Escape);
    first.run_steps(3);

    assert!(offers(&first, "kept"), "the recovery dialog stays while Escape dismisses the export question");
    assert!(first.state().ui.export.ask.is_none(), "Escape dismisses the export question first");
    first.state_mut().session.tool.brush.symmetry.x = true;
    first.state_mut().picking_symmetry_plane = true;
    first.run_steps(2);
    first.key_press(egui::Key::Escape);
    first.run_steps(3);

    assert!(!first.state().picking_symmetry_plane && offers(&first, "kept"), "Escape cancels the armed pick before recovery");
    assert!(first.state_mut().run("file.close", serde_json::json!({})).is_some());
    first.run_steps(2);

    // With no widget holding the keyboard, Escape still closes the dialog, even when a shortcut binds it
    first.state_mut().ui.keymap.insert("ui.hideUi".into(), "Escape".into());
    first.run_steps(2);
    let focused = first.ctx.memory(|memory| memory.focused());
    if let Some(focused) = focused {
        first.ctx.memory_mut(|memory| memory.surrender_focus(focused));
    }
    first.run_steps(2);
    first.key_press(egui::Key::Escape);
    first.run_steps(3);
    assert!(!offers(&first, "kept"), "Escape closes the dialog");
    assert!(!first.state().ui.hide_ui, "and does not run the command bound to it");
    first.state_mut().finish_session();
    drop(first);

    let mut closed = start();
    press(&mut closed, "Not now");
    assert!(!offers(&closed, "kept"));
    closed.state_mut().finish_session();
    drop(closed);

    let mut second = start();
    let focused = |name: &str| second.get_by_label(&format!("Recover: {name}")).is_focused();
    assert!(focused("kept") || focused("unwanted"), "the dialog takes the keyboard");

    press(&mut second, "Discard: unwanted");
    assert!(unwanted.exists(), "discarding asks first");
    assert!(second.get_by_label("Cancel: unwanted").is_focused(), "the keyboard starts on the answer that keeps the copy");
    second.key_press(egui::Key::Escape);
    second.run_steps(3);
    assert!(offers(&second, "unwanted") && unwanted.exists(), "Escape keeps the copy and the dialog");
    press(&mut second, "Discard: unwanted");

    // The action checks the selected copy, even if the folder can no longer be listed
    let extra_copies: Vec<_> = (0..=10_000).map(|index| folder.join(format!("other-{index}.tcraft"))).collect();
    for path in &extra_copies {
        std::fs::File::create(path).unwrap();
    }

    check_startup_listing_error(&folder);
    press(&mut second, "Delete copy: unwanted");
    assert!(!unwanted.exists());

    for path in extra_copies {
        std::fs::remove_file(path).unwrap();
    }

    let intact = std::fs::read(&kept).unwrap();
    std::fs::write(&kept, b"broken archive").unwrap();
    press(&mut second, "Recover: kept");
    second.run_steps(2);

    let failure = &second.state().toasts.iter().rev().find(|toast| toast.error).unwrap().text;
    assert!(second.query_all_by_label(failure).any(|node| node.accesskit_node().live() == egui::accesskit::Live::Polite), "announce the open error");
    assert!(second.get_by_label("Recover: kept").is_focused(), "return focus to the copy that failed");
    assert!(!second.state().session.project_open && kept.exists());

    second.state_mut().session.switch_to(project("work in progress"));
    second.state_mut().session.modified = true;
    press(&mut second, "Recover: kept");
    second.run_steps(2);
    second.get_by_label("Don't save").focus();
    second.run_steps(2);
    second.key_press(egui::Key::Enter);
    second.run_steps(4);

    assert!(second.state().ui.windows.unsaved.is_none(), "the replacement was attempted");

    assert_eq!(second.state().session.doc.project.name, "work in progress");
    assert!(second.state().session.modified, "a failed replacement must preserve unsaved changes");
    assert!(second.get_by_label("Recover: kept").is_focused());

    assert!(second.state_mut().run("file.close", serde_json::json!({})).is_some());
    std::fs::write(&kept, intact).unwrap();
    second.get_by_label("Recover: kept").click();

    // Both the dialog and the live notice precede the archive read
    let mut said = false;
    for _ in 0..6 {
        second.step();
        said |= second.query_all_by_label("Recovering kept...").count() >= 2 && second.state().session.doc.project.name != "kept";
    }

    assert!(said, "the dialog said it was opening before the project was read");
    assert_eq!(second.state().session.path, None, "the recovered project is saved wherever the user chooses");
    assert_eq!(second.state().session.doc.project.name, "kept");
    assert!(kept.exists());

    second.state_mut().finish_session();
    drop(second);

    let mut third = start();
    assert!(!offers(&third, "kept"), "every copy was answered");
    third.state_mut().finish_session();
    drop(third);

    check_paged_history(&folder);
}

fn check_paged_history(folder: &Path) {
    let crashed = SessionMarker::start(folder).unwrap();
    for index in 0..17 {
        let copy = if index == 16 {
            let renamed = folder.join("renamed.tcraft");
            execute(&mut project("renamed project"), "file.saveCopy", &serde_json::json!({ "path": renamed })).unwrap();
            renamed
        } else {
            let path = folder.join(format!("history-{index}-copy-0123456789abcdef.tcraft"));
            std::fs::File::create(&path).unwrap();
            path
        };
        let file = std::fs::File::options().write(true).open(&copy).unwrap();
        file.set_modified(std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(index + 1)).unwrap();
        record_origin(&copy, None, Some(crashed.id())).unwrap();
    }
    drop(crashed);

    let mut harness = start();
    assert!(offers(&harness, "renamed"));
    assert!(!offers(&harness, "history-0"));

    harness.get_by_label("Next page").focus();
    harness.run_steps(2);
    harness.key_press(egui::Key::Enter);
    harness.run_steps(3);

    assert!(harness.get_by_label("Recover: history-0").is_focused());
    assert!(harness.query_by_label("No known saved project").is_some());
    press(&mut harness, "Previous page");
    assert!(harness.get_by_label("Recover: renamed").is_focused());

    press(&mut harness, "Next page");
    press(&mut harness, "Discard: history-0");
    press(&mut harness, "Delete copy: history-0");

    assert!(offers(&harness, "renamed"));
    assert!(harness.query_by_label("Next page").is_none());
    assert!(!folder.join("history-0-copy-0123456789abcdef.tcraft").exists());

    press(&mut harness, "Recover: renamed");
    harness.run_steps(2);

    assert_eq!(harness.state().session.doc.project.name, "renamed project");
    assert!(harness.state().session.path.is_none(), "an offered copy is recovered as unsaved even after it was renamed");
    assert!(!offers(&harness, "renamed"));
    harness.state_mut().finish_session();
}

fn check_startup_listing_error(folder: &Path) {
    let crashed = SessionMarker::start(folder).unwrap();
    let marker = folder.join(format!("{}.running", crashed.id()));
    drop(crashed);

    let mut harness = start();

    let announced =
        harness.query_all_by_label_contains("Could not look for unsaved work").any(|node| node.accesskit_node().live() == egui::accesskit::Live::Polite);
    assert!(announced, "a failed listing is announced at startup");
    harness.state_mut().finish_session();
    assert!(marker.exists(), "a failed listing leaves the marker for a retry");
}
