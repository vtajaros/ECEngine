//! Right-hand Obsidian-style collapsible FolderPanel sidebar shared across
//! LooksFam, Flashcards, and Formulas.
//!
//! Features:
//! - Separate `'formula'` folder scope on Formulas vs `'study'` scope on LooksFam/Flashcards
//! - Arbitrary-depth recursive collapsible folder tree (collapsed by default like Obsidian)
//! - Top icon toolbar: New Folder, Sort (Custom Order vs A-Z), Collapse/Expand All, Toggle Sidebar
//! - Inline create (root or subfolder) & inline rename (`Enter` commits, `Esc` cancels)
//! - Right-click context menu (New Subfolder, Rename, Move to Root, Delete) + inline delete confirm
//! - Native GPUI drag-and-drop: drag decks into folders, drag folders into parent folders or root
//! - Keyboard navigation (`Up`/`Down`/`Left`/`Right`, `F2` rename, `Delete` remove)

use std::collections::{BTreeSet, HashMap, HashSet};

use ecengine_core::decks::{
    create_folder, delete_folder, move_topic_to_folder, rename_folder, set_folder_parent,
    FolderRow,
};
use gpui::{
    div, prelude::FluentBuilder, px, rgba, AnyElement, AppContext, Context, FontWeight,
    InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::Input;
use gpui_component::scroll::ScrollableElement;

use crate::app::{EcEngineApp, NavTab};
use crate::components::{icon, icon_button, lab_button, BtnVariant};
use crate::models::DeckItem;
use crate::theme::{
    accent_glow_shadow, c, card_shadows, font_ui, ACCENT, ACCENT_TINT, BG_BUTTON_DARK,
    BG_SURFACE, BG_SURFACE_ALT, BORDER_ACCENT, BORDER_DEFAULT, BORDER_SUBTLE, DANGER,
    DANGER_BORDER, DANGER_TINT, FONT_MONO, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

/// Drag payload for moving a deck card into any folder row in the sidebar.
#[derive(Debug, Clone)]
pub struct DragDeck {
    pub topic_id: String,
    pub name: String,
}

/// Drag payload for nesting/promoting a folder inside the Obsidian folder tree.
#[derive(Debug, Clone)]
pub struct DragFolder {
    pub folder_id: String,
    pub name: String,
}

#[derive(Debug, Clone)]
struct FolderNode {
    key: String,
    id: Option<String>,
    parent_id: Option<String>,
    name: String,
    count: usize,
    children: Vec<FolderNode>,
}

/// Returns `true` if `deck` belongs to `selected_key` (folder ID, folder name, or
/// `"Uncategorized"`) OR any descendant child folder via `folders.parent_id`.
pub fn deck_matches_folder(
    deck: &DeckItem,
    selected_key: &str,
    folders: &[FolderRow],
) -> bool {
    let key = selected_key.trim();
    if key.eq_ignore_ascii_case("Uncategorized") {
        let df = deck.folder_name.trim();
        if df.is_empty() || df.eq_ignore_ascii_case("Uncategorized") {
            return true;
        }
        if let Some(ref fid) = deck.folder_id {
            if folders
                .iter()
                .any(|f| f.id == *fid && f.name.trim().eq_ignore_ascii_case("Uncategorized"))
            {
                return true;
            }
        }
        return false;
    }

    let mut allowed_ids: HashSet<&str> = HashSet::new();
    let mut allowed_names: HashSet<&str> = HashSet::new();
    allowed_names.insert(key);

    let mut stack: Vec<&str> = Vec::new();
    for f in folders {
        let fname = f.name.trim();
        if f.id == key || fname == key {
            if allowed_ids.insert(f.id.as_str()) {
                stack.push(f.id.as_str());
            }
            if !fname.is_empty() {
                allowed_names.insert(fname);
            }
        }
    }

    while let Some(parent_id) = stack.pop() {
        for f in folders {
            if f.parent_id.as_deref() == Some(parent_id) && allowed_ids.insert(f.id.as_str()) {
                stack.push(f.id.as_str());
                let fname = f.name.trim();
                if !fname.is_empty() {
                    allowed_names.insert(fname);
                }
            }
        }
    }

    if let Some(ref fid) = deck.folder_id {
        if allowed_ids.contains(fid.as_str()) {
            return true;
        }
    }
    let df = deck.folder_name.trim();
    !df.is_empty() && allowed_names.contains(df)
}

/// Resolves a selected folder key (ID or name) to its human-readable display name.
pub fn resolve_folder_display_name(selected_key: &str, folders: &[FolderRow]) -> String {
    if selected_key.eq_ignore_ascii_case("Uncategorized") {
        return "Uncategorized".to_string();
    }
    folders
        .iter()
        .find(|f| f.id == selected_key || f.name.trim() == selected_key)
        .map(|f| f.name.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| selected_key.to_string())
}

fn build_recursive_node(
    row: &FolderRow,
    children_by_parent: &HashMap<String, Vec<&FolderRow>>,
    direct_by_id: &HashMap<String, usize>,
    sort_alpha: bool,
    depth: usize,
) -> FolderNode {
    let mut child_nodes = Vec::new();
    let mut child_total = 0usize;
    if depth < 16 {
        if let Some(ch_list) = children_by_parent.get(&row.id) {
            let mut sorted = ch_list.clone();
            if sort_alpha {
                sorted.sort_by_key(|a| a.name.to_lowercase());
            } else {
                sorted.sort_by(|a, b| a.order_index.cmp(&b.order_index).then(a.name.cmp(&b.name)));
            }
            for ch in sorted {
                let node = build_recursive_node(
                    ch,
                    children_by_parent,
                    direct_by_id,
                    sort_alpha,
                    depth + 1,
                );
                child_total += node.count;
                child_nodes.push(node);
            }
        }
    }
    let own = direct_by_id.get(&row.id).copied().unwrap_or(0);
    FolderNode {
        key: row.id.clone(),
        id: Some(row.id.clone()),
        parent_id: row.parent_id.clone(),
        name: row.name.trim().to_string(),
        count: own + child_total,
        children: child_nodes,
    }
}

/// Builds an arbitrary-depth recursive folder tree with rolled-up subtree deck counts.
fn build_folder_tree(
    folder_rows: &[FolderRow],
    decks: &[DeckItem],
    sort_alpha: bool,
) -> (Vec<FolderNode>, Option<FolderNode>) {
    let mut children_by_parent: HashMap<String, Vec<&FolderRow>> = HashMap::new();
    let mut roots_rows: Vec<&FolderRow> = Vec::new();
    let mut known_ids: HashSet<String> = HashSet::new();
    let mut name_to_id: HashMap<String, String> = HashMap::new();

    for r in folder_rows {
        let trimmed = r.name.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("Uncategorized") {
            continue;
        }
        known_ids.insert(r.id.clone());
        name_to_id
            .entry(trimmed.to_string())
            .or_insert_with(|| r.id.clone());
    }

    for r in folder_rows {
        let trimmed = r.name.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("Uncategorized") {
            continue;
        }
        if let Some(ref pid) = r.parent_id {
            if known_ids.contains(pid) {
                children_by_parent.entry(pid.clone()).or_default().push(r);
                continue;
            }
        }
        roots_rows.push(r);
    }

    let mut direct_by_id: HashMap<String, usize> = HashMap::new();
    let mut extra_counts: HashMap<String, usize> = HashMap::new();
    let mut uncat_count = 0usize;

    for d in decks {
        if let Some(ref fid) = d.folder_id {
            if known_ids.contains(fid) {
                *direct_by_id.entry(fid.clone()).or_insert(0) += 1;
                continue;
            }
            if folder_rows
                .iter()
                .any(|f| f.id == *fid && f.name.trim().eq_ignore_ascii_case("Uncategorized"))
            {
                uncat_count += 1;
                continue;
            }
        }
        let name = d.folder_name.trim();
        if name.is_empty() || name.eq_ignore_ascii_case("Uncategorized") {
            uncat_count += 1;
        } else if let Some(fid) = name_to_id.get(name) {
            *direct_by_id.entry(fid.clone()).or_insert(0) += 1;
        } else {
            *extra_counts.entry(name.to_string()).or_insert(0) += 1;
        }
    }

    if sort_alpha {
        roots_rows.sort_by_key(|a| a.name.to_lowercase());
    } else {
        roots_rows.sort_by(|a, b| a.order_index.cmp(&b.order_index).then(a.name.cmp(&b.name)));
    }

    let mut roots: Vec<FolderNode> = roots_rows
        .into_iter()
        .map(|r| build_recursive_node(r, &children_by_parent, &direct_by_id, sort_alpha, 0))
        .collect();

    let extra_sorted: BTreeSet<String> = extra_counts.keys().cloned().collect();
    for name in extra_sorted {
        let count = extra_counts.get(&name).copied().unwrap_or(0);
        roots.push(FolderNode {
            key: name.clone(),
            id: None,
            parent_id: None,
            name,
            count,
            children: Vec::new(),
        });
    }

    let uncat = if uncat_count > 0 {
        Some(FolderNode {
            key: "Uncategorized".to_string(),
            id: None,
            parent_id: None,
            name: "Uncategorized".to_string(),
            count: uncat_count,
            children: Vec::new(),
        })
    } else {
        None
    };

    (roots, uncat)
}

impl EcEngineApp {
    pub fn current_folder_scope(&self) -> &'static str {
        if self.nav == NavTab::Formulas {
            "formula"
        } else {
            "study"
        }
    }

    pub fn current_folders(&self) -> &[FolderRow] {
        if self.nav == NavTab::Formulas {
            &self.formula_folders
        } else {
            &self.folders
        }
    }

    pub fn commit_create_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(parent_id) = self.folder_creating_parent.clone() else {
            return;
        };
        let name = self.new_folder_input.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.folder_creating_parent = None;
            cx.notify();
            return;
        }
        let scope = self.current_folder_scope();
        let n_clone = name.clone();
        let p_clone = parent_id.clone();
        let res = self.services.db.call_blocking(move |conn| {
            create_folder(conn, &n_clone, p_clone.as_deref(), scope)
        });
        match res {
            Ok(_) => {
                self.new_folder_input
                    .update(cx, |s, cx| s.set_value("", window, cx));
                if let Some(pid) = parent_id {
                    self.folder_expanded.insert(pid);
                }
                self.folder_creating_parent = None;
                self.reload_library();
                self.set_toast(format!("Created folder \"{name}\""), false, cx);
            }
            Err(e) => {
                self.set_toast(format!("Could not create folder: {e}"), true, cx);
            }
        }
    }

    pub fn commit_rename_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(fid) = self.folder_renaming_id.clone() else {
            return;
        };
        let new_name = self.rename_folder_input.read(cx).value().trim().to_string();
        if new_name.is_empty() {
            self.folder_renaming_id = None;
            cx.notify();
            return;
        }
        let n_clone = new_name.clone();
        let res = self
            .services
            .db
            .call_blocking(move |conn| rename_folder(conn, &fid, &n_clone));
        match res {
            Ok(_) => {
                self.rename_folder_input
                    .update(cx, |s, cx| s.set_value("", window, cx));
                self.folder_renaming_id = None;
                self.reload_library();
                self.set_toast(format!("Renamed folder to \"{new_name}\""), false, cx);
            }
            Err(e) => {
                self.set_toast(format!("Could not rename folder: {e}"), true, cx);
            }
        }
    }

    pub fn execute_delete_folder(&mut self, folder_id: String, name: String, cx: &mut Context<Self>) {
        let scope = self.current_folder_scope();
        let deleted_id = folder_id.clone();
        let res = self
            .services
            .db
            .call_blocking(move |conn| delete_folder(conn, &folder_id, scope));
        self.folder_delete_confirm = None;
        match res {
            Ok(_) => {
                if self
                    .looksfam
                    .folder_filter
                    .as_deref()
                    .is_some_and(|sel| sel == deleted_id || sel == name)
                {
                    self.looksfam.folder_filter = None;
                }
                if self
                    .flashcards
                    .folder_filter
                    .as_deref()
                    .is_some_and(|sel| sel == deleted_id || sel == name)
                {
                    self.flashcards.folder_filter = None;
                }
                self.reload_library();
                self.set_toast(
                    format!("Deleted \"{name}\" (decks moved to parent/Uncategorized)"),
                    false,
                    cx,
                );
            }
            Err(e) => {
                self.set_toast(format!("Could not delete folder: {e}"), true, cx);
            }
        }
    }

    fn render_folder_node_recursive(
        &self,
        node: &FolderNode,
        depth: usize,
        path_id: &str,
        selected_folder: Option<&str>,
        on_select: &(impl Fn(&mut EcEngineApp, Option<String>, &mut Context<EcEngineApp>) + Clone + 'static),
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut out: Vec<AnyElement> = Vec::new();
        let collapsed = self.folder_panel_collapsed;
        let is_sel = selected_folder == Some(node.key.as_str())
            || selected_folder == Some(node.name.as_str());
        let is_focused = self.folder_focused_key.as_deref() == Some(node.key.as_str());
        let has_children = !node.children.is_empty();
        let is_expanded = self.folder_expanded.contains(&node.key);
        let is_renaming = node.id.is_some() && self.folder_renaming_id == node.id;
        let is_context_open = node.id.is_some()
            && self
                .folder_context_menu
                .as_ref()
                .map(|(cid, _, _)| Some(cid) == node.id.as_ref())
                .unwrap_or(false);

        if is_renaming && !collapsed {
            out.push(
                div()
                    .pl(px(8.0 + depth as f32 * 14.0))
                    .pr(px(6.0))
                    .py(px(3.0))
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(div().flex_1().min_w_0().child(Input::new(&self.rename_folder_input)))
                    .child(icon_button(
                        SharedString::from(format!("fp-ren-ok-{path_id}")),
                        "check",
                        true,
                        c(ACCENT),
                        cx.listener(|this, _, window, cx| this.commit_rename_folder(window, cx)),
                    ))
                    .child(icon_button(
                        SharedString::from(format!("fp-ren-cancel-{path_id}")),
                        "x",
                        false,
                        c(TEXT_MUTED),
                        cx.listener(|this, _, _, cx| {
                            this.folder_renaming_id = None;
                            cx.notify();
                        }),
                    ))
                    .into_any_element(),
            );
        } else {
            let fg = if is_sel { c(ACCENT) } else { c(TEXT_MUTED) };
            let target_key = node.key.clone();
            let on_sel = on_select.clone();
            let node_id_opt = node.id.clone();
            let node_name = node.name.clone();
            let has_parent = node.parent_id.is_some();

            let mut row = div()
                .id(SharedString::from(format!("fp-node-{path_id}")))
                .relative()
                .flex()
                .items_center()
                .justify_between()
                .h(px(32.0))
                .pl(if collapsed {
                    px(0.0)
                } else {
                    px(6.0 + depth as f32 * 14.0)
                })
                .pr(if collapsed { px(0.0) } else { px(8.0) })
                .rounded(px(6.0))
                .bg(if is_sel {
                    c(ACCENT_TINT)
                } else if is_focused {
                    c(BG_SURFACE_ALT)
                } else {
                    rgba(0x000000_00).into()
                })
                .border_1()
                .border_color(if is_focused {
                    c(BORDER_ACCENT)
                } else {
                    rgba(0x000000_00).into()
                })
                .cursor_pointer()
                .hover(move |s| {
                    s.bg(if is_sel {
                        c(ACCENT_TINT)
                    } else {
                        c(BG_SURFACE)
                    })
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.folder_context_menu = None;
                    this.folder_focused_key = Some(target_key.clone());
                    if has_children {
                        this.folder_expanded.insert(target_key.clone());
                    }
                    on_sel(this, Some(target_key.clone()), cx);
                }));

            // Right-click opens Obsidian-style inline context menu for DB-backed folders
            if let Some(ref fid) = node_id_opt {
                let fid_ctx = fid.clone();
                let fname_ctx = node_name.clone();
                row = row.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.folder_focused_key = Some(fid_ctx.clone());
                        this.folder_context_menu =
                            Some((fid_ctx.clone(), fname_ctx.clone(), has_parent));
                        cx.notify();
                    }),
                );

                // Make folder draggable for nesting/reparenting
                let drag_payload = DragFolder {
                    folder_id: fid.clone(),
                    name: node_name.clone(),
                };
                row = row.on_drag(drag_payload, |drag, _, _, cx| {
                    let lbl = drag.name.clone();
                    cx.new(|_| DragPreviewBadge {
                        label: format!("Folder: {lbl}"),
                    })
                });

                // Accept dropped DragFolder (nest inside this folder)
                let drop_target_id = fid.clone();
                let drop_target_name = node_name.clone();
                row = row
                    .drag_over::<DragFolder>(|style, _, _, _| {
                        style.bg(c(ACCENT_TINT)).border_color(c(ACCENT))
                    })
                    .on_drop(cx.listener(move |this, drag: &DragFolder, _, cx| {
                        if drag.folder_id == drop_target_id {
                            return;
                        }
                        let scope = this.current_folder_scope();
                        let src_id = drag.folder_id.clone();
                        let dst_id = drop_target_id.clone();
                        let res = this.services.db.call_blocking(move |conn| {
                            set_folder_parent(conn, &src_id, Some(&dst_id), scope)
                        });
                        match res {
                            Ok(_) => {
                                this.folder_expanded.insert(drop_target_id.clone());
                                this.reload_library();
                                this.set_toast(
                                    format!("Moved \"{}\" into \"{}\"", drag.name, drop_target_name),
                                    false,
                                    cx,
                                );
                            }
                            Err(e) => {
                                this.set_toast(format!("{e}"), true, cx);
                            }
                        }
                    }));

                // Accept dropped DragDeck (move deck into this folder)
                let deck_dst_id = fid.clone();
                let deck_dst_name = node_name.clone();
                row = row
                    .drag_over::<DragDeck>(|style, _, _, _| {
                        style.bg(c(ACCENT_TINT)).border_color(c(ACCENT))
                    })
                    .on_drop(cx.listener(move |this, drag: &DragDeck, _, cx| {
                        let tid = drag.topic_id.clone();
                        let fid_c = deck_dst_id.clone();
                        let fname_c = deck_dst_name.clone();
                        let res = this.services.db.call_blocking(move |conn| {
                            move_topic_to_folder(conn, &tid, Some(&fid_c), &fname_c)
                        });
                        match res {
                            Ok(_) => {
                                this.reload_library();
                                this.set_toast(
                                    format!("Moved \"{}\" → {}", drag.name, deck_dst_name),
                                    false,
                                    cx,
                                );
                            }
                            Err(e) => {
                                this.set_toast(format!("Could not move deck: {e}"), true, cx);
                            }
                        }
                    }));
            }

            // Right-edge glowing #00FF41 active indicator bar
            if is_sel {
                row = row.child(
                    div()
                        .absolute()
                        .right_0()
                        .top(px(4.0))
                        .bottom(px(4.0))
                        .w(px(3.0))
                        .rounded_l(px(3.0))
                        .bg(c(ACCENT))
                        .shadow(accent_glow_shadow()),
                );
            }

            let folder_ic = if is_sel || (has_children && is_expanded) {
                "folder-open"
            } else {
                "folder"
            };

            if collapsed {
                row = row.justify_center().child(icon(folder_ic, 15.0, fg));
            } else {
                let mut left = div()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .min_w_0()
                    .flex_1();

                if has_children {
                    let fkey = node.key.clone();
                    left = left.child(
                        div()
                            .id(SharedString::from(format!("fp-chev-{path_id}")))
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(16.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(c(BG_BUTTON_DARK)))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                if !this.folder_expanded.remove(&fkey) {
                                    this.folder_expanded.insert(fkey.clone());
                                }
                                cx.notify();
                            }))
                            .child(icon(
                                if is_expanded {
                                    "chevron-down"
                                } else {
                                    "chevron-right"
                                },
                                11.0,
                                c(TEXT_SECONDARY),
                            )),
                    );
                } else {
                    left = left.child(div().w(px(16.0)).flex_shrink_0());
                }

                left = left.child(icon(folder_ic, 13.5, fg)).child(
                    div()
                        .font_family(font_ui())
                        .text_size(px(13.5))
                        .truncate()
                        .font_weight(if is_sel {
                            FontWeight::BOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(if is_sel {
                            c(TEXT_PRIMARY)
                        } else {
                            c(TEXT_SECONDARY)
                        })
                        .child(node.name.clone()),
                );

                row = row.child(left).child(
                    div()
                        .px(px(6.0))
                        .py(px(1.0))
                        .rounded_full()
                        .bg(c(BG_BUTTON_DARK))
                        .border_1()
                        .border_color(if is_sel {
                            c(ACCENT)
                        } else {
                            c(BORDER_DEFAULT)
                        })
                        .text_size(px(9.5))
                        .font_family(FONT_MONO)
                        .text_color(if is_sel { c(ACCENT) } else { c(TEXT_MUTED) })
                        .child(node.count.to_string()),
                );
            }

            out.push(row.into_any_element());
        }

        // Right-click Obsidian context menu popover right under the folder row
        if is_context_open && !collapsed {
            if let Some((ref cid, ref cname, has_parent)) = self.folder_context_menu {
                let cid_sub = cid.clone();
                let cid_ren = cid.clone();
                let cname_ren = cname.clone();
                let cid_root = cid.clone();
                let cname_root = cname.clone();
                let cid_del = cid.clone();
                let cname_del = cname.clone();

                let mut menu = div()
                    .ml(px(14.0 + depth as f32 * 12.0))
                    .mr(px(6.0))
                    .my(px(2.0))
                    .p(px(4.0))
                    .rounded(px(7.0))
                    .bg(c(BG_SURFACE))
                    .border_1()
                    .border_color(c(BORDER_ACCENT))
                    .shadow(card_shadows())
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(context_menu_item(
                        SharedString::from(format!("fp-ctx-sub-{path_id}")),
                        "New Subfolder",
                        "folder-plus",
                        c(TEXT_PRIMARY),
                        cx.listener(move |this, _, window, cx| {
                            this.folder_context_menu = None;
                            this.folder_expanded.insert(cid_sub.clone());
                            this.folder_creating_parent = Some(Some(cid_sub.clone()));
                            this.new_folder_input.update(cx, |s, cx| {
                                s.set_value("", window, cx);
                                s.focus(window, cx);
                            });
                            cx.notify();
                        }),
                    ))
                    .child(context_menu_item(
                        SharedString::from(format!("fp-ctx-ren-{path_id}")),
                        "Rename",
                        "edit",
                        c(TEXT_PRIMARY),
                        cx.listener(move |this, _, window, cx| {
                            this.folder_context_menu = None;
                            this.folder_renaming_id = Some(cid_ren.clone());
                            let initial = cname_ren.clone();
                            this.rename_folder_input.update(cx, |s, cx| {
                                s.set_value(initial, window, cx);
                                s.focus(window, cx);
                            });
                            cx.notify();
                        }),
                    ));

                if has_parent {
                    menu = menu.child(context_menu_item(
                        SharedString::from(format!("fp-ctx-root-{path_id}")),
                        "Move to Top Level",
                        "arrow-left",
                        c(TEXT_SECONDARY),
                        cx.listener(move |this, _, _, cx| {
                            this.folder_context_menu = None;
                            let scope = this.current_folder_scope();
                            let id_c = cid_root.clone();
                            if this
                                .services
                                .db
                                .call_blocking(move |conn| set_folder_parent(conn, &id_c, None, scope))
                                .is_ok()
                            {
                                this.reload_library();
                                this.set_toast(
                                    format!("Promoted \"{cname_root}\" to top level"),
                                    false,
                                    cx,
                                );
                            }
                        }),
                    ));
                }

                menu = menu.child(context_menu_item(
                    SharedString::from(format!("fp-ctx-del-{path_id}")),
                    "Delete Folder",
                    "trash",
                    c(DANGER),
                    cx.listener(move |this, _, _, cx| {
                        this.folder_context_menu = None;
                        this.folder_delete_confirm = Some((cid_del.clone(), cname_del.clone()));
                        cx.notify();
                    }),
                ));

                out.push(menu.into_any_element());
            }
        }

        // Inline subfolder creation row directly beneath this parent folder
        if !collapsed
            && node.id.is_some()
            && self.folder_creating_parent.as_ref().and_then(|p| p.as_ref()) == node.id.as_ref()
        {
            out.push(
                div()
                    .pl(px(20.0 + depth as f32 * 14.0))
                    .pr(px(6.0))
                    .py(px(3.0))
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(div().flex_1().min_w_0().child(Input::new(&self.new_folder_input)))
                    .child(icon_button(
                        SharedString::from(format!("fp-sub-ok-{path_id}")),
                        "check",
                        true,
                        c(ACCENT),
                        cx.listener(|this, _, window, cx| this.commit_create_folder(window, cx)),
                    ))
                    .child(icon_button(
                        SharedString::from(format!("fp-sub-cancel-{path_id}")),
                        "x",
                        false,
                        c(TEXT_MUTED),
                        cx.listener(|this, _, _, cx| {
                            this.folder_creating_parent = None;
                            cx.notify();
                        }),
                    ))
                    .into_any_element(),
            );
        }

        // Recursively render children when expanded
        if !collapsed && has_children && is_expanded {
            for (ci, child) in node.children.iter().enumerate() {
                let child_path = format!("{path_id}-{ci}");
                out.extend(self.render_folder_node_recursive(
                    child,
                    depth + 1,
                    &child_path,
                    selected_folder,
                    on_select,
                    cx,
                ));
            }
        }

        out
    }

    /// Renders the right-hand Obsidian-style FolderPanel shared across LooksFam, Flashcards, and Formulas.
    pub fn render_folder_panel(
        &self,
        scope_decks: &[DeckItem],
        displayed_count: usize,
        selected_folder: Option<&str>,
        on_select: impl Fn(&mut EcEngineApp, Option<String>, &mut Context<EcEngineApp>) + Clone + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let collapsed = self.folder_panel_collapsed;
        let width = if collapsed { px(52.0) } else { px(252.0) };
        let total_count = scope_decks.len();
        let active_folders = self.current_folders();
        let (roots, uncat) = build_folder_tree(active_folders, scope_decks, self.folder_sort_alpha);
        let any_expanded = !self.folder_expanded.is_empty();
        let all_parent_ids: Vec<String> = active_folders
            .iter()
            .filter_map(|f| f.parent_id.clone())
            .collect();

        let mut list = div().flex().flex_col().gap(px(2.0));

        // "All" row (also serves as Top-Level drop zone for promoting nested folders!)
        let on_sel_all = on_select.clone();
        let all_selected = selected_folder.is_none();
        let all_row = div()
            .id("fp-all")
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .h(px(34.0))
            .px(if collapsed { px(0.0) } else { px(8.0) })
            .rounded(px(6.0))
            .bg(if all_selected {
                c(ACCENT_TINT)
            } else {
                rgba(0x000000_00).into()
            })
            .border_1()
            .border_color(rgba(0x000000_00))
            .cursor_pointer()
            .hover(move |s| {
                s.bg(if all_selected {
                    c(ACCENT_TINT)
                } else {
                    c(BG_SURFACE)
                })
            })
            .drag_over::<DragFolder>(|style, _, _, _| {
                style.bg(c(ACCENT_TINT)).border_color(c(ACCENT))
            })
            .on_drop(cx.listener(|this, drag: &DragFolder, _, cx| {
                let scope = this.current_folder_scope();
                let fid = drag.folder_id.clone();
                if this
                    .services
                    .db
                    .call_blocking(move |conn| set_folder_parent(conn, &fid, None, scope))
                    .is_ok()
                {
                    this.reload_library();
                    this.set_toast(format!("Moved \"{}\" to top level", drag.name), false, cx);
                }
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.folder_context_menu = None;
                on_sel_all(this, None, cx);
            }))
            .when(all_selected, |el| {
                el.child(
                    div()
                        .absolute()
                        .right_0()
                        .top(px(4.0))
                        .bottom(px(4.0))
                        .w(px(3.0))
                        .rounded_l(px(3.0))
                        .bg(c(ACCENT))
                        .shadow(accent_glow_shadow()),
                )
            })
            .when(collapsed, |el| {
                el.justify_center().child(icon(
                    "layout-grid",
                    15.0,
                    if all_selected { c(ACCENT) } else { c(TEXT_MUTED) },
                ))
            })
            .when(!collapsed, |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.0))
                        .child(icon(
                            "layout-grid",
                            14.0,
                            if all_selected { c(ACCENT) } else { c(TEXT_MUTED) },
                        ))
                        .child(
                            div()
                                .font_family(font_ui())
                                .text_size(px(14.0))
                                .font_weight(if all_selected {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .text_color(if all_selected {
                                    c(TEXT_PRIMARY)
                                } else {
                                    c(TEXT_SECONDARY)
                                })
                                .child("All Folders"),
                        ),
                )
                .child(
                    div()
                        .px(px(6.0))
                        .py(px(1.0))
                        .rounded_full()
                        .bg(c(BG_BUTTON_DARK))
                        .border_1()
                        .border_color(if all_selected {
                            c(ACCENT)
                        } else {
                            c(BORDER_DEFAULT)
                        })
                        .text_size(px(9.5))
                        .font_family(FONT_MONO)
                        .text_color(if all_selected { c(ACCENT) } else { c(TEXT_MUTED) })
                        .child(total_count.to_string()),
                )
            });
        list = list.child(all_row);

        // Inline root-folder creation input
        if !collapsed && matches!(self.folder_creating_parent, Some(None)) {
            list = list.child(
                div()
                    .px(px(6.0))
                    .py(px(4.0))
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(div().flex_1().min_w_0().child(Input::new(&self.new_folder_input)))
                    .child(icon_button(
                        "fp-root-create-ok",
                        "check",
                        true,
                        c(ACCENT),
                        cx.listener(|this, _, window, cx| this.commit_create_folder(window, cx)),
                    ))
                    .child(icon_button(
                        "fp-root-create-cancel",
                        "x",
                        false,
                        c(TEXT_MUTED),
                        cx.listener(|this, _, _, cx| {
                            this.folder_creating_parent = None;
                            cx.notify();
                        }),
                    )),
            );
        }

        // Recursive multi-level tree
        for (ri, root) in roots.iter().enumerate() {
            let elems = self.render_folder_node_recursive(
                root,
                0,
                &format!("r{ri}"),
                selected_folder,
                &on_select,
                cx,
            );
            for el in elems {
                list = list.child(el);
            }
        }

        // Uncategorized drop-target row at bottom
        if let Some(unc) = uncat {
            let is_sel = selected_folder == Some("Uncategorized");
            let on_sel_u = on_select.clone();
            let u_row = div()
                .id("fp-uncat")
                .relative()
                .flex()
                .items_center()
                .justify_between()
                .h(px(32.0))
                .px(if collapsed { px(0.0) } else { px(8.0) })
                .rounded(px(6.0))
                .bg(if is_sel {
                    c(ACCENT_TINT)
                } else {
                    rgba(0x000000_00).into()
                })
                .border_1()
                .border_color(rgba(0x000000_00))
                .cursor_pointer()
                .hover(move |s| {
                    s.bg(if is_sel {
                        c(ACCENT_TINT)
                    } else {
                        c(BG_SURFACE)
                    })
                })
                .drag_over::<DragDeck>(|style, _, _, _| {
                    style.bg(c(ACCENT_TINT)).border_color(c(ACCENT))
                })
                .on_drop(cx.listener(|this, drag: &DragDeck, _, cx| {
                    let tid = drag.topic_id.clone();
                    if this
                        .services
                        .db
                        .call_blocking(move |conn| {
                            move_topic_to_folder(conn, &tid, None, "Uncategorized")
                        })
                        .is_ok()
                    {
                        this.reload_library();
                        this.set_toast(
                            format!("Moved \"{}\" → Uncategorized", drag.name),
                            false,
                            cx,
                        );
                    }
                }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.folder_context_menu = None;
                    on_sel_u(this, Some("Uncategorized".into()), cx);
                }))
                .when(collapsed, |el| {
                    el.justify_center().child(icon(
                        "folder",
                        14.0,
                        if is_sel { c(ACCENT) } else { c(TEXT_MUTED) },
                    ))
                })
                .when(!collapsed, |el| {
                    el.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7.0))
                            .child(icon(
                                if is_sel { "folder-open" } else { "folder" },
                                13.5,
                                if is_sel { c(ACCENT) } else { c(TEXT_MUTED) },
                            ))
                            .child(
                                div()
                                    .font_family(font_ui())
                                    .text_size(px(13.5))
                                    .text_color(if is_sel {
                                        c(TEXT_PRIMARY)
                                    } else {
                                        c(TEXT_MUTED)
                                    })
                                    .child(unc.name),
                            ),
                    )
                    .child(
                        div()
                            .px(px(6.0))
                            .py(px(1.0))
                            .rounded_full()
                            .bg(c(BG_BUTTON_DARK))
                            .border_1()
                            .border_color(c(BORDER_DEFAULT))
                            .text_size(px(9.5))
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_MUTED))
                            .child(unc.count.to_string()),
                    )
                });
            list = list.child(u_row);
        }

        // Obsidian-style compact top icon toolbar
        let header = if collapsed {
            div()
                .flex()
                .justify_center()
                .pb(px(10.0))
                .border_b_1()
                .border_color(c(BORDER_SUBTLE))
                .child(icon_button(
                    "fp-toggle-collapse",
                    "panel-right",
                    false,
                    c(ACCENT),
                    cx.listener(|this, _, _, cx| {
                        this.folder_panel_collapsed = !this.folder_panel_collapsed;
                        let next = this.folder_panel_collapsed;
                        if let Ok(u) = this
                            .services
                            .ui_state
                            .update(|s| s.folder_sidebar_collapsed = next)
                        {
                            this.ui_state = u;
                        }
                        cx.notify();
                    }),
                ))
        } else {
            let expand_ids = all_parent_ids.clone();
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .pb(px(10.0))
                .border_b_1()
                .border_color(c(BORDER_SUBTLE))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(icon_button(
                                    "fp-toggle-collapse",
                                    "panel-right",
                                    false,
                                    c(ACCENT),
                                    cx.listener(|this, _, _, cx| {
                                        this.folder_panel_collapsed = !this.folder_panel_collapsed;
                                        let next = this.folder_panel_collapsed;
                                        if let Ok(u) = this
                                            .services
                                            .ui_state
                                            .update(|s| s.folder_sidebar_collapsed = next)
                                        {
                                            this.ui_state = u;
                                        }
                                        cx.notify();
                                    }),
                                ))
                                .child(
                                    div()
                                        .font_family(font_ui())
                                        .text_size(px(14.5))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(TEXT_PRIMARY))
                                        .child(if self.nav == NavTab::Formulas {
                                            "Formula Folders"
                                        } else {
                                            "Folders"
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(2.0))
                                .child(icon_button(
                                    "fp-add-root",
                                    "folder-plus",
                                    matches!(self.folder_creating_parent, Some(None)),
                                    c(ACCENT),
                                    cx.listener(|this, _, window, cx| {
                                        this.folder_context_menu = None;
                                        if matches!(this.folder_creating_parent, Some(None)) {
                                            this.folder_creating_parent = None;
                                        } else {
                                            this.folder_creating_parent = Some(None);
                                            this.new_folder_input.update(cx, |s, cx| {
                                                s.set_value("", window, cx);
                                                s.focus(window, cx);
                                            });
                                        }
                                        cx.notify();
                                    }),
                                ))
                                .child(icon_button(
                                    "fp-sort-toggle",
                                    "sort",
                                    self.folder_sort_alpha,
                                    c(ACCENT),
                                    cx.listener(|this, _, _, cx| {
                                        this.folder_sort_alpha = !this.folder_sort_alpha;
                                        this.set_toast(
                                            if this.folder_sort_alpha {
                                                "Folders sorted A–Z"
                                            } else {
                                                "Folders sorted by custom order"
                                            },
                                            false,
                                            cx,
                                        );
                                    }),
                                ))
                                .child(icon_button(
                                    "fp-collapse-expand-all",
                                    "chevrons-up-down",
                                    any_expanded,
                                    c(TEXT_SECONDARY),
                                    cx.listener(move |this, _, _, cx| {
                                        if !this.folder_expanded.is_empty() {
                                            this.folder_expanded.clear();
                                        } else {
                                            for id in &expand_ids {
                                                this.folder_expanded.insert(id.clone());
                                            }
                                        }
                                        cx.notify();
                                    }),
                                )),
                        ),
                )
        };

        // Inline delete confirmation banner
        let delete_banner = if !collapsed {
            self.folder_delete_confirm.as_ref().map(|(fid, fname)| {
                let fid_c = fid.clone();
                let fname_c = fname.clone();
                div()
                    .p(px(9.0))
                    .rounded(px(8.0))
                    .bg(c(DANGER_TINT))
                    .border_1()
                    .border_color(c(DANGER_BORDER))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(TEXT_PRIMARY))
                            .child(format!("Delete \"{fname}\"?")),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(c(TEXT_SECONDARY))
                            .child("Decks stay safe and move to parent or Uncategorized."),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(lab_button(
                                "fp-del-confirm",
                                "Delete",
                                Some("trash"),
                                BtnVariant::Danger,
                                cx.listener(move |this, _, _, cx| {
                                    this.execute_delete_folder(fid_c.clone(), fname_c.clone(), cx);
                                }),
                            ))
                            .child(lab_button(
                                "fp-del-cancel",
                                "Cancel",
                                None,
                                BtnVariant::Ghost,
                                cx.listener(|this, _, _, cx| {
                                    this.folder_delete_confirm = None;
                                    cx.notify();
                                }),
                            )),
                    )
            })
        } else {
            None
        };

        // Footer status
        let footer = if collapsed {
            div()
                .pt(px(8.0))
                .border_t_1()
                .border_color(c(BORDER_SUBTLE))
                .flex()
                .justify_center()
                .child(
                    div()
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(5.0))
                        .bg(c(BG_BUTTON_DARK))
                        .text_size(px(9.5))
                        .font_family(FONT_MONO)
                        .text_color(c(ACCENT))
                        .child(displayed_count.to_string()),
                )
                .into_any_element()
        } else {
            let folder_display = selected_folder
                .map(|k| format!("Folder: {}", resolve_folder_display_name(k, active_folders)))
                .unwrap_or_else(|| "Right-click folder to edit · Drag to nest".into());

            div()
                .pt(px(10.0))
                .border_t_1()
                .border_color(c(BORDER_SUBTLE))
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .text_xs()
                        .font_family(FONT_MONO)
                        .text_color(c(ACCENT))
                        .child(format!("Showing {displayed_count} of {total_count}")),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(c(TEXT_MUTED))
                        .truncate()
                        .child(folder_display),
                )
                .into_any_element()
        };

        div()
            .w(width)
            .h_full()
            .flex_shrink_0()
            .bg(rgba(0x0A0D10_66))
            .border_l_1()
            .border_color(c(BORDER_SUBTLE))
            .px(px(10.0))
            .py(px(12.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(header)
            .when_some(delete_banner, |this, b| this.child(b))
            .child(div().flex_1().min_h_0().overflow_y_scrollbar().child(list))
            .child(footer)
            .into_any_element()
    }
}

fn context_menu_item(
    id: SharedString,
    label: &'static str,
    icon_name: &'static str,
    color: gpui::Hsla,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .w_full()
        .px(px(8.0))
        .py(px(5.0))
        .rounded(px(5.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .cursor_pointer()
        .hover(|s| s.bg(c(BG_SURFACE_ALT)))
        .on_click(on_click)
        .child(icon(icon_name, 13.0, color))
        .child(
            div()
                .font_family(font_ui())
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(color)
                .child(label),
        )
}

pub struct DragDeckPreview {
    pub label: String,
}

impl gpui::Render for DragDeckPreview {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(10.0))
            .py(px(5.0))
            .rounded(px(6.0))
            .bg(c(BG_SURFACE))
            .border_1()
            .border_color(c(ACCENT))
            .shadow(card_shadows())
            .font_family(font_ui())
            .text_xs()
            .font_weight(FontWeight::BOLD)
            .text_color(c(ACCENT))
            .child(format!("Move deck: {}", self.label))
    }
}

struct DragPreviewBadge {
    label: String,
}

impl gpui::Render for DragPreviewBadge {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(10.0))
            .py(px(5.0))
            .rounded(px(6.0))
            .bg(c(BG_SURFACE))
            .border_1()
            .border_color(c(ACCENT))
            .shadow(card_shadows())
            .font_family(font_ui())
            .text_xs()
            .font_weight(FontWeight::BOLD)
            .text_color(c(ACCENT))
            .child(self.label.clone())
    }
}
