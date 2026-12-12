//! The dialogs that hold the input while they are open, one over another

use crate::theme::Tokens;

/// The dialogs that hold the input, each as its veil's layer and its window's layer: the open ones bottom first, in
/// the order they opened, and the ones held so far this frame
#[derive(Clone, Default)]
pub(crate) struct HeldDialogs {
    open: Vec<(egui::LayerId, egui::LayerId)>,
    this_frame: Vec<(egui::LayerId, egui::LayerId)>,
}

impl HeldDialogs {
    fn id() -> egui::Id {
        egui::Id::unique("held_dialogs")
    }

    /// The layer of the dialog or window made with `id` by `windows::dialog` or `windows::window`
    pub(crate) fn layer(id: &str) -> egui::LayerId {
        egui::LayerId::new(egui::Order::Middle, egui::Id::unique(id))
    }

    /// The open dialog that holds the input, if any. egui's own `Modal`s (the channel manager, the bake set picker)
    /// sit in the `Foreground` order and are not dialogs here; ours are windows in the `Middle` order.
    pub(crate) fn top(ctx: &egui::Context) -> Option<egui::LayerId> {
        ctx.memory(|memory| memory.top_modal_layer()).filter(|layer| layer.order == egui::Order::Middle)
    }

    /// Make the dialog or window made with `id` modal for this frame: once `windows::show` has drawn every dialog,
    /// the last one opened is the top modal layer, so the panels, other windows and the views behind it take no
    /// pointer or keyboard input (nor do the shortcuts, `menus`, or the floating panels, `docking::input_blocked`),
    /// and a veil under it shows that they wait. Call it on each frame the dialog shows, from `windows::show`.
    pub(crate) fn hold(ctx: &egui::Context, id: &str) {
        let layer = Self::layer(id);
        let screen = ctx.content_rect();
        let veil = Tokens::get(ctx).backdrop;
        let backdrop =
            egui::Area::new(egui::Id::unique(id).with("backdrop")).order(egui::Order::Middle).fixed_pos(screen.min).constrain(false).show(ctx, |ui| {
                ui.painter().rect_filled(screen, 0.0, veil);
                ui.allocate_rect(screen, egui::Sense::click_and_drag());
            });

        // Its dialog goes right above the veil: a sublayer follows its parent
        ctx.set_sublayer(backdrop.response.layer_id, layer);
        ctx.data_mut(|data| data.get_temp_mut_or_default::<HeldDialogs>(Self::id()).this_frame.push((backdrop.response.layer_id, layer)));
    }

    /// Stack the dialogs held this frame above the other windows, the last one opened on top, and make it the modal
    /// layer. Dialogs open one over another (Unsaved Changes over New Project), and each one already open keeps its
    /// place.
    pub(crate) fn stack(ctx: &egui::Context) {
        let open = ctx.data_mut(|data| {
            let held = data.get_temp_mut_or_default::<HeldDialogs>(Self::id());
            let this_frame = std::mem::take(&mut held.this_frame);
            held.open.retain(|dialog| this_frame.contains(dialog));
            for dialog in this_frame {
                if !held.open.contains(&dialog) {
                    held.open.push(dialog);
                }
            }
            held.open.clone()
        });
        let Some(&(_, top)) = open.last() else { return };

        let veils: Vec<_> = open.iter().map(|&(veil, _)| veil).collect();
        ctx.memory_mut(|memory| {
            memory.areas_mut().set_layer_order(&veils);
            memory.set_modal_layer(top);
        });
    }
}
