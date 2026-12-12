//! After a run that did not close normally, a dialog offers the autosave copies it left that may hold work their saved
//! projects lack: recover one, show it in its folder, or discard it. What is left unanswered is offered again

use std::collections::HashSet;
use std::path::Path;

use egui::{Role, Ui, WidgetInfo};
use serde_json::json;
use texturecraft_engine::autosave_cmds::{AutosaveCopy, copies, is_current_copy};
use texturecraft_engine::session_marker::SessionMarker;

use crate::autosave_name::project_stem;
use crate::i18n::{tr, trf};
use crate::recovery_opening::RecoveryOpening;
use crate::recovery_request::RecoveryRequest;
use crate::widgets::primary_button;
use crate::{TextureCraftApp, user_dir};

/// The dialog's first width
const DIALOG_WIDTH_POINTS: f32 = 420.0;
/// The most height the list takes before it scrolls
const LIST_HEIGHT_POINTS: f32 = 280.0;
/// Bound layout and accessibility work per frame while keeping every copy reachable by keyboard
const COPIES_PER_PAGE: usize = 16;
/// Stable egui layer for the recovery dialog and its keyboard controls
const DIALOG_ID: &str = "autosave_recovery";

/// The interrupted runs this app has taken on, and the copies of theirs still unanswered
pub(crate) struct AutosaveRecovery {
    markers: Vec<SessionMarker>,
    copies: Vec<AutosaveCopy>,
    /// Closed by Not now: the copies stay unanswered
    closed: bool,
    /// The path of the copy waiting for the answer to its delete question
    deleting: Option<String>,
    page: usize,
    /// The row whose safest answer should take keyboard focus on the next frame
    focus_row: Option<usize>,
    /// The copy being opened: the dialog says so for a frame before the app stops to read it
    opening: Option<RecoveryOpening>,
}

impl TextureCraftApp {
    /// Mark this run in the autosave folder and offer what interrupted runs left there. The desktop app calls this
    /// once at startup; scripted runs do not, so no dialog covers their window
    pub fn watch_sessions(&mut self) {
        if self.session_marker.is_some() {
            return;
        }

        let folder = user_dir(crate::autosave_name::AUTOSAVE_DIR);
        match SessionMarker::start(&folder) {
            Ok(marker) => self.session_marker = Some(marker),
            Err(error) => {
                log::warn!("could not mark this session for recovery: {error}");
                self.toast(trf("Automatic recovery may be unavailable for this session: {error}", &[("error", &error)]), true);
                self.announce_latest_toast();
            }
        }

        match AutosaveRecovery::of(&folder) {
            Ok(recovery) => self.autosave_recovery = recovery,
            Err(error) => {
                log::warn!("could not look for interrupted sessions and their autosaves: {error}");
                self.toast(trf("Could not look for unsaved work: {error}", &[("error", &error)]), true);
                self.announce_latest_toast();
            }
        }
    }

    /// A normal quit: retire this run's marker and those of the interrupted runs whose copies were all answered
    pub fn finish_session(&mut self) {
        if let Some(marker) = self.session_marker.take() {
            retire(marker);
        }

        if let Some(mut recovery) = self.autosave_recovery.take() {
            retire_answered(&mut recovery.markers, &recovery.copies);
        }
    }

    /// Remove the answered copy and report whether it belonged to the recovery list
    pub(crate) fn answer_recovery(&mut self, path: &Path) -> bool {
        let Some(recovery) = &mut self.autosave_recovery else { return false };
        let Some(index) = recovery.copies.iter().position(|copy| Path::new(&copy.path) == path) else { return false };

        recovery.copies.remove(index);
        if recovery.deleting.as_deref().is_some_and(|asked| Path::new(asked) == path) {
            recovery.deleting = None;
        }

        recovery.focus(index.min(recovery.copies.len().saturating_sub(1)));
        true
    }

    /// Restore keyboard focus and announce an error after an attempted recovery
    pub(crate) fn recovery_failed(&mut self, path: &str) {
        if let Some(recovery) = &mut self.autosave_recovery
            && !recovery.closed
            && let Some(index) = recovery.copies.iter().position(|copy| copy.path == path)
        {
            recovery.focus(index);
            self.announce_latest_toast();
        }
    }
}

fn retire(marker: SessionMarker) {
    if let Err(error) = marker.retire() {
        log::warn!("could not remove a session marker: {error}");
    }
}

/// Retire markers with no unanswered copies, leaving the others locked for their caller
fn retire_answered(markers: &mut Vec<SessionMarker>, copies: &[AutosaveCopy]) {
    let outstanding: HashSet<&str> = copies.iter().filter_map(|copy| copy.session.as_deref()).collect();
    for marker in markers.extract_if(.., |marker| !outstanding.contains(marker.id())) {
        retire(marker);
    }
}

impl AutosaveRecovery {
    /// Offer newer copies left by interrupted runs. A marker with nothing to offer is retired.
    /// A listing error releases the locks and leaves the markers for a later start.
    fn of(folder: &Path) -> std::io::Result<Option<Self>> {
        let mut markers = SessionMarker::claim_interrupted(folder)?;
        if markers.is_empty() {
            return Ok(None);
        }

        let mut offered = copies(folder)?;
        let interrupted: HashSet<&str> = markers.iter().map(SessionMarker::id).collect();
        offered.retain(|copy| copy.newer && copy.session.as_deref().is_some_and(|id| interrupted.contains(id)));

        offered.shrink_to_fit();
        retire_answered(&mut markers, &offered);
        Ok((!offered.is_empty()).then_some(Self { markers, copies: offered, closed: false, deleting: None, page: 0, focus_row: Some(0), opening: None }))
    }

    fn focus(&mut self, index: usize) {
        self.page = index / COPIES_PER_PAGE;
        self.focus_row = Some(index);
    }

    fn cancel_discard(&mut self) {
        if let Some(path) = self.deleting.take()
            && let Some(index) = self.copies.iter().position(|copy| copy.path == path)
        {
            self.focus(index);
        }
    }
}

/// Whether the dialog is on screen
pub(crate) fn visible(app: &TextureCraftApp) -> bool {
    app.autosave_recovery.as_ref().is_some_and(|recovery| !recovery.closed && !recovery.copies.is_empty())
}

/// Whether another surface owns Escape while the recovery window is open
pub(crate) fn escape_taken(app: &TextureCraftApp, ctx: &egui::Context) -> bool {
    let windows = &app.ui.windows;
    let export = &app.ui.export;
    egui::Popup::is_any_open(ctx)
        || ctx.memory(|memory| memory.top_modal_layer().is_some())
        || crate::framework::focused_widget(ctx).and_then(|id| ctx.read_response(id)).is_some_and(|widget| widget.layer_id.id != egui::Id::unique(DIALOG_ID))
        || crate::color_picker::open_window(ctx).is_some()
        || windows.unsaved.is_some()
        || windows.confirm_reset_ui
        || windows.project_config.is_some()
        || windows.import_resources.is_some()
        || export.ask.is_some()
        || export.pending_drop.is_some()
        || app.layer_pick_list.is_some()
        || app.picking_color.is_some()
        || app.picking_id_color.is_some()
        || app.picking_symmetry_plane
        || crate::generator_point_pick::armed(ctx).is_some()
}

/// Route Escape before user shortcuts when recovery owns the key.
pub(crate) fn keys_in(app: &mut TextureCraftApp, input: &mut egui::InputState) {
    if !input.consume_key(egui::Modifiers::NONE, egui::Key::Escape) {
        return;
    }

    if let Some(recovery) = &mut app.autosave_recovery
        && recovery.opening.is_none()
    {
        if recovery.deleting.is_some() {
            recovery.cancel_discard();
        } else {
            recovery.closed = true;
        }
    }
}

/// Whether `copy` can be acted on; otherwise says why not
fn check(app: &mut TextureCraftApp, copy: &AutosaveCopy) -> bool {
    match is_current_copy(copy) {
        Ok(true) => return true,
        Ok(false) => stale(app, copy),
        Err(error) => {
            app.toast(trf("Could not read the autosave copy: {error}", &[("error", &error)]), true);
            app.recovery_failed(&copy.path);
        }
    }

    false
}

pub(crate) fn show(app: &mut TextureCraftApp, ctx: &egui::Context) {
    if !visible(app) || app.ui.windows.unsaved.is_some() {
        return;
    }

    let escape = ctx.input(|input| input.key_pressed(egui::Key::Escape)) && !escape_taken(app, ctx);
    let Some(recovery) = &mut app.autosave_recovery else { return };

    if let Some(opening) = &mut recovery.opening {
        if opening.announced {
            open_copy(app);
            return;
        }

        opening.announced = true;
        ctx.request_repaint();
    }

    let focus_row = recovery.focus_row.take();
    let escape = escape && recovery.opening.is_none();
    let asking = recovery.deleting.is_some();
    let mut open = true;
    let mut not_now = false;
    let mut request = None;

    crate::windows::dialog(ctx, DIALOG_ID, tr("Recover Unsaved Work"), &mut open).default_width(DIALOG_WIDTH_POINTS).show(ctx, |ui| {
        ui.label(tr("TextureCraft did not close normally. These autosave copies may hold work your saved projects lack."));
        ui.separator();

        let pages = recovery.copies.len().div_ceil(COPIES_PER_PAGE);
        if pages > 1 {
            ui.add_enabled_ui(recovery.opening.is_none(), |ui| {
                ui.horizontal(|ui| {
                    let page = recovery.page;
                    let previous = ui.add_enabled(page > 0, egui::Button::new(tr("Previous page"))).clicked();
                    ui.label(trf("Page {page} of {pages}", &[("page", &(page + 1)), ("pages", &pages)]));
                    let next = ui.add_enabled(page + 1 < pages, egui::Button::new(tr("Next page"))).clicked();

                    if previous || next {
                        recovery.deleting = None;
                        let selected_page = if previous { page - 1 } else { page + 1 };
                        recovery.focus(selected_page * COPIES_PER_PAGE);
                    }
                });
            });
        }

        let first = recovery.page * COPIES_PER_PAGE;
        egui::ScrollArea::vertical().id_salt(("recovery_copies", recovery.page)).max_height(LIST_HEIGHT_POINTS).auto_shrink([false, true]).show(ui, |ui| {
            for (index, copy) in recovery.copies.iter().enumerate().skip(first).take(COPIES_PER_PAGE) {
                let deleting = recovery.deleting.as_deref() == Some(copy.path.as_str());
                let opening = recovery.opening.is_some();
                ui.add_enabled_ui(!opening, |ui| row(ui, index, copy, deleting, focus_row == Some(index), &mut request));
                ui.separator();
            }
        });
        if let Some(opening) = &recovery.opening {
            let name = recovery.copies.iter().find(|copy| copy.path == opening.path).map_or_else(String::new, |copy| project_stem(&copy.name).to_owned());
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(trf("Recovering {name}...", &[("name", &name)]));
            });
        } else {
            not_now = ui.button(tr("Not now")).clicked();
        }
    });

    // Escape answers the delete question first, then closes the dialog
    if escape {
        if asking {
            request = Some(RecoveryRequest::Keep);
        } else {
            not_now = true;
        }
    }

    // Keep a pending open until the next frame reads its copy
    if let Some(request) = request {
        answer(app, request);
    } else if (not_now || !open)
        && let Some(recovery) = &mut app.autosave_recovery
        && recovery.opening.is_none()
    {
        recovery.closed = true;
    }
}

/// One copy and its buttons; `focus` moves the keyboard to its safest answer
fn row(ui: &mut Ui, index: usize, copy: &AutosaveCopy, deleting: bool, focus: bool, request: &mut Option<RecoveryRequest>) {
    let name = project_stem(&copy.name);
    ui.strong(name);
    ui.label(trf("Autosaved {time}", &[("time", &local_time(&copy.modified))]));
    match &copy.saved_project {
        Some(project) => ui.label(trf("Project: {path}", &[("path", project)])),
        None => ui.label(tr("No known saved project")),
    };

    ui.horizontal_wrapped(|ui| {
        if deleting {
            ui.label(tr("Delete this copy? This cannot be undone."));
            if named_button(ui, egui::Button::new(tr("Delete copy")), tr("Delete copy"), name).clicked() {
                *request = Some(RecoveryRequest::Discard(index));
            }

            let keep = named_button(ui, egui::Button::new(tr("Cancel")), tr("Cancel"), name);
            if focus {
                keep.request_focus();
            }
            if keep.clicked() {
                *request = Some(RecoveryRequest::Keep);
            }

            return;
        }

        let recover = ui.add(primary_button(ui, tr("Recover")));
        name_button(&recover, tr("Recover"), name);
        if focus {
            recover.request_focus();
        }
        if recover.clicked() {
            *request = Some(RecoveryRequest::Recover(index));
        }
        if named_button(ui, egui::Button::new(tr("Show in folder")), tr("Show in folder"), name).clicked() {
            *request = Some(RecoveryRequest::Show(index));
        }
        if named_button(ui, egui::Button::new(tr("Discard")), tr("Discard"), name).clicked() {
            *request = Some(RecoveryRequest::AskToDiscard(index));
        }
    });
}

fn named_button(ui: &mut Ui, button: egui::Button<'_>, label: &str, copy: &str) -> egui::Response {
    let response = ui.add(button);
    name_button(&response, label, copy);
    response
}

/// Every row has the same buttons, so a screen reader hears which copy each acts on
fn name_button(response: &egui::Response, label: &str, copy: &str) {
    let name = format!("{label}: {copy}");
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
}

fn answer(app: &mut TextureCraftApp, request: RecoveryRequest) {
    let Some(recovery) = &mut app.autosave_recovery else { return };
    let index = match request {
        RecoveryRequest::Keep => {
            recovery.cancel_discard();
            return;
        }
        RecoveryRequest::Recover(index) | RecoveryRequest::Show(index) | RecoveryRequest::AskToDiscard(index) | RecoveryRequest::Discard(index) => index,
    };
    let Some(copy) = recovery.copies.get(index).cloned() else { return };

    if matches!(request, RecoveryRequest::Recover(_)) {
        // Opening a project stops the app until it is read, so the dialog says what is happening first
        let name = project_stem(&copy.name).to_owned();
        recovery.opening = Some(RecoveryOpening { path: copy.path, announced: false });
        app.toast(trf("Recovering {name}...", &[("name", &name)]), false);
        app.announce_latest_toast();
        return;
    }

    if !check(app, &copy) {
        return;
    }

    let Some(recovery) = &mut app.autosave_recovery else { return };
    match request {
        RecoveryRequest::Recover(_) => {}
        RecoveryRequest::Show(_) => {
            let folder = Path::new(&copy.path).parent().map(Path::to_path_buf).unwrap_or_default();
            if let Err(error) = app.file_dialogs.show_folder(&folder) {
                app.toast(trf("Could not show {folder}: {error}", &[("folder", &folder.display()), ("error", &error)]), true);
                app.announce_latest_toast();
            }
        }
        RecoveryRequest::AskToDiscard(_) => {
            recovery.deleting = Some(copy.path);
            recovery.focus(index);
        }
        RecoveryRequest::Discard(_) => {
            if app.run("project.autosave.discard", json!({ "path": copy.path })).is_some() {
                app.answer_recovery(Path::new(&copy.path));
            } else {
                app.recovery_failed(&copy.path);
            }
        }
        RecoveryRequest::Keep => {}
    }
}

/// A copy this run's autosave replaced since the list was made
fn stale(app: &mut TextureCraftApp, copy: &AutosaveCopy) {
    app.answer_recovery(Path::new(&copy.path));
    app.toast(trf("{name} has changed since this list was made", &[("name", &project_stem(&copy.name))]), true);
    app.announce_latest_toast();
}

/// Open the copy Recover was pressed for, now that the dialog has said so
fn open_copy(app: &mut TextureCraftApp) {
    let Some(recovery) = &mut app.autosave_recovery else { return };
    let Some(opening) = recovery.opening.take() else { return };
    let Some(index) = recovery.copies.iter().position(|copy| copy.path == opening.path) else { return };
    let copy = recovery.copies[index].clone();

    // Return to this row if the unsaved-changes question is canceled
    recovery.focus(index);

    if check(app, &copy) {
        crate::windows::open_path(app, &copy.path);
    }
}

/// The RFC 3339 time `modified` in local time, as written when it is not one
fn local_time(modified: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(modified)
        .map_or_else(|_| modified.to_owned(), |time| time.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string())
}
