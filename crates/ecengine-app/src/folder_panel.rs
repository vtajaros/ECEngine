//! Right-hand collapsible FolderPanel sidebar mirroring the original ECEngine layout.
//!
//! Renders `All` + nested folder tree with clickable `▸`/`▾` expand/collapse chevrons +
//! `Uncategorized`, exact `#00FF41` right-edge glowing active bar, subtree-accurate deck
//! counts, quick folder creation, and status footer.

use std::collections::{BTreeSet, HashMap, HashSet};

use ecengine_core::decks::{create_folder, FolderRow};
use gpui::{
    div, prelude::FluentBuilder, px, rgba, AnyElement, Context, FontWeight, InteractiveElement,
    IntoElement, MouseButton, ParentElement, SharedString, StatefulInteractiveElement, Styled,
};
use gpui_component::input::Input;
use gpui_component::scroll::ScrollableElement;

use crate::app::EcEngineApp;
use crate::components::{icon, icon_button, lab_button, BtnVariant};
use crate::models::DeckItem;
use crate::theme::{
    accent_glow_shadow, c, ACCENT, ACCENT_TINT, BG_BUTTON_DARK, BG_SIDEBAR, BG_SURFACE,
    BORDER_DEFAULT, BORDER_SUBTLE, FONT_MONO, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

#[derive(Debug, Clone)]
struct FolderNode {
    key: String,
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

    // Seed with every FolderRow matching selected_key by ID or name, then expand full subtree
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

/// Builds the folder tree from `FolderRow`s + any extra deck folder names in O(F + D)
/// time (zero nested HashSet scans), ensuring subtree counts always match `deck_matches_folder` 1:1.
fn build_folder_tree(
    folder_rows: &[FolderRow],
    decks: &[DeckItem],
) -> (Vec<FolderNode>, Option<FolderNode>) {
    let mut children_by_parent: HashMap<String, Vec<&FolderRow>> = HashMap::new();
    let mut roots_rows: Vec<&FolderRow> = Vec::new();
    let mut known_names: HashSet<String> = HashSet::new();
    let mut known_ids: HashSet<String> = HashSet::new();
    let mut name_to_id: HashMap<String, String> = HashMap::new();

    for r in folder_rows {
        let trimmed = r.name.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("Uncategorized") {
            continue;
        }
        known_names.insert(trimmed.to_string());
        known_ids.insert(r.id.clone());
        name_to_id
            .entry(trimmed.to_string())
            .or_insert_with(|| r.id.clone());
        if let Some(ref pid) = r.parent_id {
            if folder_rows.iter().any(|p| &p.id == pid) {
                children_by_parent.entry(pid.clone()).or_default().push(r);
                continue;
            }
        }
        roots_rows.push(r);
    }

    // Single O(D) pass: assign each deck to its direct folder_id (or resolved name / Uncategorized)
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

    roots_rows.sort_by(|a, b| a.order_index.cmp(&b.order_index).then(a.name.cmp(&b.name)));

    let mut roots = Vec::new();
    for r in roots_rows {
        let mut child_nodes = Vec::new();
        let mut child_total = 0usize;
        if let Some(ch_list) = children_by_parent.get(&r.id) {
            let mut sorted = ch_list.clone();
            sorted.sort_by(|a, b| a.order_index.cmp(&b.order_index).then(a.name.cmp(&b.name)));
            for ch in sorted {
                let cname = ch.name.trim().to_string();
                let ccount = direct_by_id.get(&ch.id).copied().unwrap_or(0);
                child_total += ccount;
                child_nodes.push(FolderNode {
                    key: ch.id.clone(),
                    name: cname,
                    count: ccount,
                    children: Vec::new(),
                });
            }
        }
        let rname = r.name.trim().to_string();
        let own = direct_by_id.get(&r.id).copied().unwrap_or(0);
        roots.push(FolderNode {
            key: r.id.clone(),
            name: rname,
            count: own + child_total,
            children: child_nodes,
        });
    }

    // Add any deck folder names not present in `folders` table (sorted alphabetically)
    let extra_sorted: BTreeSet<String> = extra_counts.keys().cloned().collect();
    for name in extra_sorted {
        let count = extra_counts.get(&name).copied().unwrap_or(0);
        roots.push(FolderNode {
            key: name.clone(),
            name,
            count,
            children: Vec::new(),
        });
    }

    let uncat = if uncat_count > 0 {
        Some(FolderNode {
            key: "Uncategorized".to_string(),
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
    /// Renders the right-hand collapsible FolderPanel shared across LooksFam, Flashcards, and Formulas.
    pub fn render_folder_panel(
        &self,
        scope_decks: &[DeckItem],
        displayed_count: usize,
        selected_folder: Option<&str>,
        on_select: impl Fn(&mut EcEngineApp, Option<String>, &mut Context<EcEngineApp>) + Clone + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let collapsed = self.folder_panel_collapsed;
        let width = if collapsed { px(54.0) } else { px(242.0) };
        let total_count = scope_decks.len();
        let (roots, uncat) = build_folder_tree(&self.folders, scope_decks);

        let make_row = |id: SharedString,
                        label: String,
                        count: usize,
                        icon_name: &'static str,
                        is_selected: bool,
                        indent: bool,
                        chevron: Option<(SharedString, String, bool)>, // (id, folder_key, is_expanded)
                        cx: &mut Context<Self>| {
            let fg = if is_selected {
                c(ACCENT)
            } else {
                c(TEXT_MUTED)
            };

            let mut row = div()
                .id(id)
                .relative()
                .flex()
                .items_center()
                .justify_between()
                .h(px(36.0))
                .pl(if collapsed {
                    px(0.0)
                } else if indent {
                    px(26.0)
                } else {
                    px(8.0)
                })
                .pr(if collapsed { px(0.0) } else { px(10.0) })
                .rounded(px(6.0))
                .bg(if is_selected {
                    c(ACCENT_TINT)
                } else {
                    rgba(0x000000_00).into()
                })
                .cursor_pointer()
                .hover(move |s| {
                    s.bg(if is_selected {
                        c(ACCENT_TINT)
                    } else {
                        c(BG_SURFACE)
                    })
                });

            // Right-edge glowing #00FF41 active indicator bar
            if is_selected {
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

            if collapsed {
                row = row.justify_center().child(icon(icon_name, 15.0, fg));
            } else {
                let mut left = div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .min_w_0()
                    .flex_1();

                if let Some((chev_id, folder_key, is_expanded)) = chevron {
                    left = left.child(
                        div()
                            .id(chev_id)
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(18.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(c(BG_BUTTON_DARK)))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                if !this.collapsed_folders.remove(&folder_key) {
                                    this.collapsed_folders.insert(folder_key.clone());
                                }
                                cx.notify();
                            }))
                            .child(icon(
                                if is_expanded {
                                    "chevron-down"
                                } else {
                                    "chevron-right"
                                },
                                12.0,
                                c(TEXT_SECONDARY),
                            )),
                    );
                } else if !indent {
                    left = left.child(div().w(px(18.0)).flex_shrink_0());
                }

                left = left.child(icon(icon_name, 14.0, fg)).child(
                    div()
                        .text_sm()
                        .truncate()
                        .font_weight(if is_selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(if is_selected {
                            c(TEXT_PRIMARY)
                        } else {
                            c(TEXT_SECONDARY)
                        })
                        .child(label),
                );

                row = row.child(left).child(
                    div()
                        .px(px(6.5))
                        .py(px(1.5))
                        .rounded_full()
                        .bg(c(BG_BUTTON_DARK))
                        .border_1()
                        .border_color(if is_selected {
                            c(ACCENT)
                        } else {
                            c(BORDER_DEFAULT)
                        })
                        .text_size(px(10.0))
                        .font_family(FONT_MONO)
                        .text_color(if is_selected {
                            c(ACCENT)
                        } else {
                            c(TEXT_MUTED)
                        })
                        .child(count.to_string()),
                );
            }

            row
        };

        // Build list items
        let mut list = div().flex().flex_col().gap(px(3.0));

        // "All" row
        let on_sel_all = on_select.clone();
        let all_row = make_row(
            "fp-all".into(),
            "All".into(),
            total_count,
            "layout-grid",
            selected_folder.is_none(),
            false,
            None,
            cx,
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            on_sel_all(this, None, cx);
        }));
        list = list.child(all_row);

        // Root & child folders
        for (ri, root) in roots.iter().enumerate() {
            let is_sel = selected_folder == Some(root.key.as_str())
                || selected_folder == Some(root.name.as_str());
            let has_children = !root.children.is_empty();
            let is_expanded = !self.collapsed_folders.contains(&root.key);
            let target_key = root.key.clone();
            let on_sel = on_select.clone();

            let chevron = if has_children {
                Some((
                    SharedString::from(format!("fp-chev-{ri}")),
                    root.key.clone(),
                    is_expanded,
                ))
            } else {
                None
            };

            let r_row = make_row(
                format!("fp-root-{ri}").into(),
                root.name.clone(),
                root.count,
                if is_sel || (has_children && is_expanded) {
                    "folder-open"
                } else {
                    "folder"
                },
                is_sel,
                false,
                chevron,
                cx,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                on_sel(this, Some(target_key.clone()), cx);
            }));
            list = list.child(r_row);

            if !collapsed && has_children && is_expanded {
                for (ci, child) in root.children.iter().enumerate() {
                    let c_sel = selected_folder == Some(child.key.as_str())
                        || selected_folder == Some(child.name.as_str());
                    let c_key = child.key.clone();
                    let on_sel_c = on_select.clone();
                    let c_row = make_row(
                        format!("fp-child-{ri}-{ci}").into(),
                        child.name.clone(),
                        child.count,
                        if c_sel { "folder-open" } else { "folder" },
                        c_sel,
                        true,
                        None,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        on_sel_c(this, Some(c_key.clone()), cx);
                    }));
                    list = list.child(c_row);
                }
            }
        }

        // Uncategorized row at bottom
        if let Some(unc) = uncat {
            let is_sel = selected_folder == Some("Uncategorized");
            let on_sel_u = on_select.clone();
            let u_row = make_row(
                "fp-uncat".into(),
                unc.name,
                unc.count,
                if is_sel { "folder-open" } else { "folder" },
                is_sel,
                false,
                None,
                cx,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                on_sel_u(this, Some("Uncategorized".into()), cx);
            }));
            list = list.child(u_row);
        }

        // Header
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
                        cx.notify();
                    }),
                ))
        } else {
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
                                .gap(px(8.0))
                                .child(icon_button(
                                    "fp-toggle-collapse",
                                    "panel-right",
                                    false,
                                    c(ACCENT),
                                    cx.listener(|this, _, _, cx| {
                                        this.folder_panel_collapsed = !this.folder_panel_collapsed;
                                        cx.notify();
                                    }),
                                ))
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(TEXT_PRIMARY))
                                        .child("Folders"),
                                ),
                        )
                        .child(icon_button(
                            "fp-add-toggle",
                            if self.creating_folder {
                                "x"
                            } else {
                                "folder-plus"
                            },
                            self.creating_folder,
                            c(ACCENT),
                            cx.listener(|this, _, _, cx| {
                                this.creating_folder = !this.creating_folder;
                                cx.notify();
                            }),
                        )),
                )
                .when(self.creating_folder, |this| {
                    this.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(div().flex_1().child(Input::new(&self.new_folder_input)))
                            .child(lab_button(
                                "fp-add-confirm",
                                "Add",
                                None,
                                BtnVariant::Primary,
                                cx.listener(|this, _, window, cx| {
                                    let name = this
                                        .new_folder_input
                                        .read(cx)
                                        .value()
                                        .trim()
                                        .to_string();
                                    if name.is_empty() {
                                        return;
                                    }
                                    let n_clone = name.clone();
                                    let res = this.services.db.call_blocking(move |conn| {
                                        create_folder(conn, &n_clone, None, "study")
                                    });
                                    match res {
                                        Ok(_) => {
                                            this.new_folder_input.update(cx, |s, cx| {
                                                s.set_value("", window, cx)
                                            });
                                            this.creating_folder = false;
                                            this.reload_library();
                                            this.set_toast(
                                                format!("Created folder \"{name}\""),
                                                false,
                                                cx,
                                            );
                                        }
                                        Err(e) => {
                                            this.set_toast(
                                                format!("Could not create folder: {e}"),
                                                true,
                                                cx,
                                            );
                                        }
                                    }
                                }),
                            )),
                    )
                })
        };

        // Footer status
        let footer = if collapsed {
            div().into_any_element()
        } else {
            let folder_display = selected_folder
                .map(|k| format!("Folder: {}", resolve_folder_display_name(k, &self.folders)))
                .unwrap_or_else(|| "All folders".into());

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
                        .text_size(px(11.0))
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
            .bg(c(BG_SIDEBAR))
            .border_l_1()
            .border_color(c(BORDER_SUBTLE))
            .px(px(10.0))
            .py(px(14.0))
            .flex()
            .flex_col()
            .justify_between()
            .gap(px(10.0))
            .child(header)
            .child(div().flex_1().w_full().overflow_y_scrollbar().child(list))
            .child(footer)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_folder(id: &str, name: &str, parent_id: Option<&str>) -> FolderRow {
        FolderRow {
            id: id.into(),
            name: name.into(),
            parent_id: parent_id.map(str::to_string),
            order_index: 0,
            deck_count: 0,
        }
    }

    fn mk_deck(id: &str, folder_id: Option<&str>, folder_name: &str) -> DeckItem {
        DeckItem {
            id: id.into(),
            name: id.into(),
            subject: "ELECS".into(),
            subject_code: "ELECS".into(),
            description: String::new(),
            folder_id: folder_id.map(str::to_string),
            folder_name: folder_name.into(),
            tags: Vec::new(),
            is_favorite: false,
            created_at: None,
            card_count: 10,
            types: vec!["mcq".into()],
            mastery: 0.0,
            bookmark_count: 0,
        }
    }

    #[test]
    fn parent_folder_matches_all_descendants_and_folder_id() {
        let folders = vec![
            mk_folder("f-excel", "EXCEL", None),
            mk_folder("f-lec", "Lecture", Some("f-excel")),
            mk_folder("f-p2", "Pre^2-Boards", Some("f-excel")),
            mk_folder("f-pb", "Pre-Boards", Some("f-excel")),
            mk_folder("f-rc", "RC Exam", None),
        ];
        let decks = vec![
            mk_deck("d1", Some("f-lec"), "Lecture"),
            mk_deck("d2", Some("f-p2"), "Pre^2-Boards"),
            mk_deck("d3", Some("f-pb"), "Pre-Boards"),
            mk_deck("d4", Some("f-rc"), "RC Exam"),
            mk_deck("d5", None, ""),
        ];

        // Clicking parent folder EXCEL (by ID or name) matches all 3 child-folder decks
        let excel_by_id = decks
            .iter()
            .filter(|d| deck_matches_folder(d, "f-excel", &folders))
            .count();
        let excel_by_name = decks
            .iter()
            .filter(|d| deck_matches_folder(d, "EXCEL", &folders))
            .count();
        assert_eq!(excel_by_id, 3);
        assert_eq!(excel_by_name, 3);

        // Clicking a single child folder matches only its own decks
        let lec_only = decks
            .iter()
            .filter(|d| deck_matches_folder(d, "f-lec", &folders))
            .count();
        assert_eq!(lec_only, 1);

        // RC Exam matches via folder_id
        let rc_cnt = decks
            .iter()
            .filter(|d| deck_matches_folder(d, "f-rc", &folders))
            .count();
        assert_eq!(rc_cnt, 1);

        // Empty folder_name falls into Uncategorized
        let uncat_cnt = decks
            .iter()
            .filter(|d| deck_matches_folder(d, "Uncategorized", &folders))
            .count();
        assert_eq!(uncat_cnt, 1);

        // Tree count badge matches filtered count 1:1
        let (roots, uncat) = build_folder_tree(&folders, &decks);
        let excel_node = roots.iter().find(|n| n.name == "EXCEL").unwrap();
        assert_eq!(excel_node.count, 3);
        assert_eq!(excel_node.children.len(), 3);
        assert_eq!(uncat.unwrap().count, 1);
    }
}
