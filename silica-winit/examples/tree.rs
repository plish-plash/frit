//! Tree views: the folders on the disk, read as they are expanded, and an outline whose items can be moved.
//!
//! Run it with, optionally, the folder to show:
//!
//! ```sh
//! cargo run -p silica-winit --example tree -- /usr/share
//! ```
//!
//! It shows how to:
//! - add the items inside another only when it is expanded;
//! - act on a single click, as a sidebar does;
//! - change a tree whose items the app keeps no other record of, by their ids;
//! - move items by dragging them onto another, with commands that do the same from the keyboard.

use std::path::{Path, PathBuf};

use silica_app::WindowOptions;
use silica_gui::*;
use silica_winit::run;

/// The folders inside `path`, in order, or none if it can't be read.
fn folders_in(path: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(path).into_iter().flatten().flatten();
    let mut folders: Vec<PathBuf> = entries
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .collect();
    folders.sort();
    folders
}

/// A tree of the folders inside `top`, which shows the one clicked in `status`.
fn folder_tree(gui: &mut Gui, top: PathBuf, status: WidgetId<Label>) -> WidgetId<TreeView<PathBuf>> {
    let tree = TreeView::builder("Folders", |gui, path: &PathBuf| {
        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
        Label::builder(&name).ellipsize().build(gui).into()
    })
    .on_expanded(|mut context, id| {
        let tree = context.widget();
        let gui = context.gui();
        // It was expanded before, so the folders in it are there.
        if !tree.children(gui, Some(id)).is_empty() {
            return;
        }
        // Reading a folder can take long, on a network for example, so an app would do it on another thread, and insert
        // the folders when they arrive as a message. Nothing happens then if the item was removed meanwhile.
        let folders = tree.item(gui, id).map(|path| folders_in(&path)).unwrap_or_default();
        let empty = folders.is_empty();
        for folder in tree.extend(gui, Some(id), folders) {
            tree.set_has_children(gui, folder, true);
        }
        if empty {
            // No arrow after all.
            tree.set_has_children(gui, id, false);
        }
    })
    .activate_on_click(true)
    .on_activated(move |mut context, id| {
        let tree = context.widget();
        let gui = context.gui();
        if let Some(path) = tree.item(gui, id) {
            status.set_text(gui, &path.display().to_string());
        }
    })
    .grow()
    .build(gui, |_, _| {});
    let top = tree.insert(gui, None, top);
    tree.set_has_children(gui, top, true);
    tree.set_expanded(gui, top, true);
    tree
}

/// A tree of plants that can be rearranged, where any number of items can be selected.
fn plant_tree(gui: &mut Gui) -> WidgetId<TreeView<String, MultipleSelection>> {
    let tree = TreeView::multiple_builder("Plants", |gui, name: &String| {
        Label::builder(name).ellipsize().build(gui).into()
    })
    .grow()
    .build(gui, |_, _| {});
    let mut add = |parent, name: &str| tree.insert(gui, parent, name.to_string());
    let trees = add(None, "Trees");
    let broadleaf = add(Some(trees), "Broadleaf");
    for name in ["Beech", "Birch", "Oak"] {
        add(Some(broadleaf), name);
    }
    let conifers = add(Some(trees), "Conifers");
    for name in ["Larch", "Pine", "Yew"] {
        add(Some(conifers), name);
    }
    let herbs = add(None, "Herbs");
    for name in ["Mint", "Sage", "Thyme"] {
        add(Some(herbs), name);
    }
    add(None, "Moss");
    tree.set_expanded(gui, trees, true);
    tree.set_expanded(gui, broadleaf, true);

    let remove = Command::builder("Remove")
        .icon(IconRole::EDIT_DELETE)
        .role(CommandRole::DELETE)
        .shortcut(Shortcut::new(Modifiers::NONE, Key::Delete))
        .build(gui, move |mut context| {
            let gui = context.gui();
            // One inside another that was selected too is gone with it, and removing it again does nothing.
            for id in tree.selected_items(gui) {
                tree.remove(gui, id);
            }
        });
    // Each does from the keyboard what dragging does: into the item above, or out of the one around it.
    let move_in = Command::builder("Move In")
        .icon(IconRole::GO_NEXT)
        .shortcut(Shortcut::new(Modifiers::COMMAND, Key::ArrowRight))
        .build(gui, move |mut context| {
            let gui = context.gui();
            for id in tree.selected_items(gui) {
                let siblings = tree.children(gui, tree.parent(gui, id));
                let position = siblings.iter().position(|sibling| *sibling == id);
                if let Some(before) = position.and_then(|position| position.checked_sub(1)) {
                    put_in(gui, tree, id, siblings[before]);
                }
            }
        });
    let move_out = Command::builder("Move Out")
        .icon(IconRole::GO_PREVIOUS)
        .shortcut(Shortcut::new(Modifiers::COMMAND, Key::ArrowLeft))
        .build(gui, move |mut context| {
            let gui = context.gui();
            for id in tree.selected_items(gui) {
                if let Some(parent) = tree.parent(gui, id) {
                    let around = tree.parent(gui, parent);
                    let siblings = tree.children(gui, around);
                    let after = siblings.iter().position(|sibling| *sibling == parent);
                    tree.move_item(gui, id, around, after.map_or(0, |position| position + 1));
                }
            }
        });
    tree.set_selection_actions(gui, [move_out, move_in, remove]);

    // The selected items can be dragged, carrying their ids, onto any other item of the tree.
    tree.set_drag(gui, move_in, |items| {
        DragData::new().with_value(items.iter().map(|(id, _)| *id).collect::<Vec<_>>())
    });
    tree.set_item_drop_targets(gui, move |target, _| {
        Some(DropTarget::value(
            move_in,
            move |mut context, dropped: Vec<TreeItemId>| {
                for id in dropped {
                    put_in(context.gui(), tree, id, target);
                }
            },
        ))
    });
    tree
}

/// Moves `id` to the end of what is inside `target`, and shows it there.
fn put_in(gui: &mut Gui, tree: WidgetId<TreeView<String, MultipleSelection>>, id: TreeItemId, target: TreeItemId) {
    tree.set_expanded(gui, target, true);
    let others = tree
        .children(gui, Some(target))
        .into_iter()
        .filter(|child| *child != id);
    let end = others.count();
    tree.move_item(gui, id, Some(target), end);
}

fn build_gui(gui: &mut Gui) -> NodeId {
    let top = std::env::args_os().nth(1).map(PathBuf::from);
    let top = top.or_else(|| std::env::current_dir().ok()).unwrap_or_default();
    let status = Label::builder("Click a folder, or expand it with its arrow.")
        .ellipsize()
        .build(gui);
    let folders = folder_tree(gui, top, status);
    let plants = plant_tree(gui);
    let panes = Splitter::builder("Folders", folders, plants)
        .pane_width(280)
        .grow()
        .build(gui);
    Gui::column()
        .gap(MetricRole::SPACING_UNRELATED)
        .child(panes)
        .child(status)
        .build(gui)
}

fn main() {
    let options = WindowOptions::new("Tree Example").size(LogicalSize::new(640, 480));
    run(options, Themes::built_in(), (), build_gui);
}
