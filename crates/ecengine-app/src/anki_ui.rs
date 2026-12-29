//! Native GPUI Anki `.apkg` Import Preview / Report Modal & Export `.apkg` actions.

use std::path::PathBuf;

use ecengine_core::export::anki::{export_decks_to_apkg, AnkiExportOptions};
use ecengine_core::import::anki::{
    import_apkg_into_db, inspect_apkg_preview, AnkiDuplicatePolicy, AnkiImportOptions,
    AnkiImportPreview, AnkiImportReport,
};
use gpui::{
    div, prelude::FluentBuilder, px, rgba, AnyElement, Context, FontWeight, InteractiveElement,
    IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled,
};

use crate::app::{default_save_dir, EcEngineApp, NavTab};
use crate::components::{icon, lab_button, subject_filter_pill, BtnVariant, IsolatedScrollExt};
use crate::theme::{
    c, card_shadows, font_display, font_ui, ACCENT, ACCENT_TINT, BG_BUTTON_DARK, BG_SURFACE,
    BG_SURFACE_ALT, BORDER_ACCENT, BORDER_DEFAULT, BORDER_SUBTLE, DANGER, DANGER_BORDER,
    DANGER_TINT, FONT_MONO, INFO, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY, WARN,
};

#[derive(Debug, Clone)]
pub struct AnkiModalState {
    pub open: bool,
    pub source_path: Option<PathBuf>,
    pub loading_preview: bool,
    pub importing: bool,
    pub error: Option<String>,
    pub preview: Option<AnkiImportPreview>,
    pub report: Option<AnkiImportReport>,
    pub selected_subject: String,
    pub duplicate_policy: AnkiDuplicatePolicy,
    pub import_scheduling: bool,
    pub request_id: u64,
}

impl Default for AnkiModalState {
    fn default() -> Self {
        Self {
            open: false,
            source_path: None,
            loading_preview: false,
            importing: false,
            error: None,
            preview: None,
            report: None,
            selected_subject: "ELECS".to_string(),
            duplicate_policy: AnkiDuplicatePolicy::Skip,
            import_scheduling: false,
            request_id: 0,
        }
    }
}

impl AnkiModalState {
    pub fn reset(&mut self) {
        self.request_id = self.request_id.wrapping_add(1);
        self.open = false;
        self.source_path = None;
        self.loading_preview = false;
        self.importing = false;
        self.error = None;
        self.preview = None;
        self.report = None;
    }
}

impl EcEngineApp {
    /// Opens a native file dialog to pick an `.apkg` archive, then inspects it off-thread
    /// and displays the Anki Import Preview Modal.
    pub fn anki_open_import_picker(&mut self, cx: &mut Context<Self>) {
        if self.anki_modal.importing {
            return;
        }
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Select Anki Deck Package (.apkg)".into()),
        });
        let db = self.services.db.clone();
        let rt = self.rt.clone();
        let default_subject = self
            .config
            .active_subjects()
            .into_iter()
            .next()
            .unwrap_or_else(|| "ELECS".to_string());

        cx.spawn(async move |entity, cx| {
            let Some(path) = rx
                .await
                .ok()
                .and_then(|r| r.ok())
                .flatten()
                .and_then(|v| v.into_iter().next())
            else {
                return;
            };

            let path_for_state = path.clone();
            let req_id_opt = entity
                .update(cx, |app, cx| {
                    if app.anki_modal.importing {
                        return None;
                    }
                    app.anki_modal.request_id = app.anki_modal.request_id.wrapping_add(1);
                    let req_id = app.anki_modal.request_id;
                    app.anki_modal.open = true;
                    app.anki_modal.source_path = Some(path_for_state);
                    app.anki_modal.loading_preview = true;
                    app.anki_modal.importing = false;
                    app.anki_modal.error = None;
                    app.anki_modal.preview = None;
                    app.anki_modal.report = None;
                    app.anki_modal.selected_subject = default_subject.clone();
                    app.anki_modal.duplicate_policy = AnkiDuplicatePolicy::Skip;
                    app.anki_modal.import_scheduling = false;
                    cx.notify();
                    Some(req_id)
                })
                .ok()
                .flatten();
            let Some(req_id) = req_id_opt else {
                return;
            };

            let res = rt
                .spawn(async move {
                    db.call(move |conn| inspect_apkg_preview(&path, conn)).await
                })
                .await;

            let _ = entity.update(cx, |app, cx| {
                if !app.anki_modal.open || app.anki_modal.request_id != req_id {
                    return;
                }
                app.anki_modal.loading_preview = false;
                match res {
                    Ok(Ok(preview)) => {
                        // Auto-detect subject on whole-word deck tokens (avoids `EST` matching `Test`)
                        let active = app.config.active_subjects();
                        if let Some(first_deck) = preview.decks.first() {
                            let tokens: Vec<String> = first_deck
                                .full_name
                                .split(|c: char| !c.is_ascii_alphanumeric())
                                .filter(|t| !t.is_empty())
                                .map(|t| t.to_ascii_uppercase())
                                .collect();
                            if let Some(matched) = active.iter().find(|s| {
                                let su = s.to_ascii_uppercase();
                                tokens.iter().any(|t| t == &su)
                            }) {
                                app.anki_modal.selected_subject = matched.clone();
                            }
                        }
                        app.anki_modal.preview = Some(preview);
                    }
                    Ok(Err(e)) => {
                        app.anki_modal.error = Some(e.to_string());
                    }
                    Err(e) => {
                        app.anki_modal.error = Some(format!("Preview worker error: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Commits the previewed `.apkg` archive transactionally into ECEngine's SQLite DB
    /// and managed media storage, then shows the Import Report.
    pub fn anki_execute_import(&mut self, cx: &mut Context<Self>) {
        if self.anki_modal.importing {
            return;
        }
        let Some(path) = self.anki_modal.source_path.clone() else {
            return;
        };

        let opts = AnkiImportOptions {
            subject: self.anki_modal.selected_subject.clone(),
            duplicate_policy: self.anki_modal.duplicate_policy,
            import_scheduling: self.anki_modal.import_scheduling,
            root_folder_override: None,
        };
        let db = self.services.db.clone();
        let images_dir = self.services.config.resolve_images_path();
        let audio_dir = self.services.config.resolve_audio_media_path();
        let img_idx = self.services.images.clone();
        let rt = self.rt.clone();

        self.anki_modal.importing = true;
        self.anki_modal.error = None;
        cx.notify();

        cx.spawn(async move |entity, cx| {
            let res = rt
                .spawn(async move {
                    db.call(move |conn| {
                        import_apkg_into_db(
                            &path,
                            conn,
                            &images_dir,
                            &audio_dir,
                            Some(&img_idx),
                            &opts,
                        )
                    })
                    .await
                })
                .await;

            let _ = entity.update(cx, |app, cx| {
                app.anki_modal.importing = false;
                match res {
                    Ok(Ok(report)) => {
                        app.reload_library();
                        app.set_toast(
                            format!(
                                "Anki import complete: {} imported, {} updated, {} skipped",
                                report.imported_cards, report.updated_cards, report.skipped_cards
                            ),
                            false,
                            cx,
                        );
                        app.anki_modal.report = Some(report);
                    }
                    Ok(Err(e)) => {
                        app.anki_modal.error = Some(format!("Import failed: {e}"));
                    }
                    Err(e) => {
                        app.anki_modal.error = Some(format!("Import worker failed: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Opens a native Save dialog and exports selected ECEngine decks to a universal Anki `.apkg`.
    pub fn anki_export_decks_picker(
        &mut self,
        topic_ids: Option<Vec<String>>,
        card_types: Option<Vec<String>>,
        suggested_filename: String,
        include_scheduling: bool,
        cx: &mut Context<Self>,
    ) {
        let suggested = if suggested_filename.ends_with(".apkg") {
            suggested_filename
        } else {
            format!("{suggested_filename}.apkg")
        };
        let rx = cx.prompt_for_new_path(&default_save_dir(), Some(&suggested));
        let db = self.services.db.clone();
        let images_dir = self.services.config.resolve_images_path();
        let audio_dir = self.services.config.resolve_audio_media_path();
        let img_idx = self.services.images.clone();
        let rt = self.rt.clone();

        cx.spawn(async move |entity, cx| {
            let Some(mut dest) = rx.await.ok().and_then(|r| r.ok()).flatten() else {
                return;
            };
            if dest.extension().is_none() {
                dest.set_extension("apkg");
            }

            let opts = AnkiExportOptions {
                topic_ids,
                include_scheduling,
                card_types,
            };
            let res = rt
                .spawn(async move {
                    db.call(move |conn| {
                        export_decks_to_apkg(
                            conn,
                            &images_dir,
                            &audio_dir,
                            Some(&img_idx),
                            &dest,
                            &opts,
                        )
                    })
                    .await
                })
                .await;

            let _ = entity.update(cx, |app, cx| match res {
                Ok(Ok(rep)) => {
                    app.settings.show_json_export_modal = false;
                    let miss_note = if rep.missing_media.is_empty() {
                        String::new()
                    } else {
                        format!(" ({} missing media skipped)", rep.missing_media.len())
                    };
                    app.set_toast(
                        format!(
                            "Exported {} deck(s), {} card(s), {} media to .apkg{miss_note}",
                            rep.decks_exported, rep.cards_exported, rep.media_exported
                        ),
                        false,
                        cx,
                    );
                }
                Ok(Err(e)) => app.set_toast(format!("Anki .apkg export failed: {e}"), true, cx),
                Err(e) => app.set_toast(format!("Export task error: {e}"), true, cx),
            });
        })
        .detach();
    }

    /// Renders the root-level Anki Import Preview & Final Report modal.
    pub fn render_anki_import_modal(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.anki_modal.open {
            return None;
        }
        let st = &self.anki_modal;

        let stat_box = |label: &'static str, value: String, color| {
            div()
                .flex_1()
                .min_w(px(90.0))
                .px(px(10.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .bg(c(BG_SURFACE_ALT))
                .border_1()
                .border_color(c(BORDER_SUBTLE))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .font_family(font_display())
                        .text_size(px(18.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(color)
                        .child(value),
                )
                .child(
                    div()
                        .font_family(font_ui())
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(TEXT_MUTED))
                        .child(label),
                )
        };

        let body_content: AnyElement = if st.loading_preview {
            div()
                .py(px(44.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .child(icon("loader", 24.0, c(ACCENT)))
                .child(
                    div()
                        .font_family(font_ui())
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(TEXT_SECONDARY))
                        .child("Validating .apkg archive, decompressing database, and scanning media…"),
                )
                .into_any_element()
        } else if let Some(ref rep) = st.report {
            // Final Import Report View
            let mut report_col = div()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(
                    div()
                        .p(px(12.0))
                        .rounded(px(8.0))
                        .bg(c(ACCENT_TINT))
                        .border_1()
                        .border_color(c(BORDER_ACCENT))
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(icon("check-circle", 18.0, c(ACCENT)))
                        .child(
                            div()
                                .flex_1()
                                .font_family(font_ui())
                                .text_sm()
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(TEXT_PRIMARY))
                                .child(format!(
                                    "Import completed cleanly ({})",
                                    rep.format_label
                                )),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(stat_box("IMPORTED", rep.imported_cards.to_string(), c(ACCENT)))
                        .child(stat_box("UPDATED", rep.updated_cards.to_string(), c(INFO)))
                        .child(stat_box("SKIPPED", rep.skipped_cards.to_string(), c(TEXT_SECONDARY)))
                        .child(stat_box(
                            "DECKS",
                            (rep.decks_created + rep.decks_reused).to_string(),
                            c(TEXT_PRIMARY),
                        ))
                        .child(stat_box(
                            "MEDIA SAVED",
                            (rep.media_images_saved + rep.media_audio_saved).to_string(),
                            c(ACCENT),
                        )),
                );

            if !rep.missing_media.is_empty() {
                report_col = report_col.child(
                    div()
                        .p(px(10.0))
                        .rounded(px(8.0))
                        .bg(rgba(0xF59E0B_14))
                        .border_1()
                        .border_color(rgba(0xF59E0B_55))
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .font_family(font_ui())
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(WARN))
                                .child(format!(
                                    "Missing media referenced ({}):",
                                    rep.missing_media.len()
                                )),
                        )
                        .child(
                            div()
                                .font_family(FONT_MONO)
                                .text_xs()
                                .text_color(c(TEXT_SECONDARY))
                                .child(
                                    rep.missing_media
                                        .iter()
                                        .take(10)
                                        .cloned()
                                        .collect::<Vec<_>>()
                                        .join(", "),
                                ),
                        ),
                );
            }

            if !rep.unsupported_features.is_empty() {
                report_col = report_col.child(
                    div()
                        .p(px(10.0))
                        .rounded(px(8.0))
                        .bg(c(BG_SURFACE_ALT))
                        .border_1()
                        .border_color(c(BORDER_SUBTLE))
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .font_family(font_ui())
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(TEXT_SECONDARY))
                                .child("Template notices:"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(c(TEXT_MUTED))
                                .child(rep.unsupported_features.join(" · ")),
                        ),
                );
            }

            report_col.into_any_element()
        } else if let Some(ref preview) = st.preview {
            // Preview & Import Options View
            let mut col = div()
                .flex()
                .flex_col()
                .gap(px(14.0))
                // Format & filename banner
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .flex_wrap()
                        .child(
                            div()
                                .font_family(FONT_MONO)
                                .text_xs()
                                .text_color(c(TEXT_SECONDARY))
                                .child(preview.source_filename.clone()),
                        )
                        .child(
                            div()
                                .px(px(8.0))
                                .py(px(3.0))
                                .rounded(px(5.0))
                                .bg(c(ACCENT_TINT))
                                .border_1()
                                .border_color(c(BORDER_ACCENT))
                                .font_family(font_ui())
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(ACCENT))
                                .child(preview.format_label.clone()),
                        ),
                )
                // Summary metrics
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(stat_box("NOTES", preview.total_notes.to_string(), c(TEXT_PRIMARY)))
                        .child(stat_box("CARDS", preview.total_cards.to_string(), c(ACCENT)))
                        .child(stat_box(
                            "CLOZE",
                            preview.total_cloze_cards.to_string(),
                            c(INFO),
                        ))
                        .child(stat_box(
                            "IMAGES / AUDIO",
                            format!("{} / {}", preview.image_count, preview.audio_count),
                            c(TEXT_PRIMARY),
                        ))
                        .child(stat_box(
                            "DUPLICATES",
                            preview.total_duplicates.to_string(),
                            if preview.total_duplicates > 0 {
                                c(WARN)
                            } else {
                                c(TEXT_MUTED)
                            },
                        )),
                );

            // Target Subject selector
            let mut subj_row = div().flex().flex_wrap().items_center().gap(px(6.0));
            for (si, code) in self.config.active_subjects().into_iter().enumerate() {
                let active = st.selected_subject.eq_ignore_ascii_case(&code);
                let label = self.config.subject_label(&code);
                let color_rgb = Some(self.config.subject_color_rgb(&code));
                let owned = code.clone();
                subj_row = subj_row.child(subject_filter_pill(
                    format!("anki-subj-{si}"),
                    &code,
                    label,
                    color_rgb,
                    active,
                    cx.listener(move |this, _, _, cx| {
                        this.anki_modal.selected_subject = owned.clone();
                        cx.notify();
                    }),
                ));
            }
            col = col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .font_family(font_ui())
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT_SECONDARY))
                            .child("TARGET SUBJECT"),
                    )
                    .child(subj_row),
            );

            // Duplicate policy selector (3 modes) + optional SM-2 scheduling toggle
            let policy_btn = |id: &'static str,
                              lbl: &'static str,
                              pol: AnkiDuplicatePolicy,
                              cur: AnkiDuplicatePolicy,
                              cx: &mut Context<Self>| {
                let active = cur == pol;
                div()
                    .id(id)
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded(px(6.0))
                    .bg(if active {
                        c(ACCENT_TINT)
                    } else {
                        c(BG_SURFACE_ALT)
                    })
                    .border_1()
                    .border_color(if active {
                        c(ACCENT)
                    } else {
                        c(BORDER_DEFAULT)
                    })
                    .cursor_pointer()
                    .font_family(font_ui())
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(if active {
                        c(ACCENT)
                    } else {
                        c(TEXT_SECONDARY)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.anki_modal.duplicate_policy = pol;
                        cx.notify();
                    }))
                    .child(lbl)
            };

            let import_sched = st.import_scheduling;
            col = col.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .font_family(font_ui())
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_SECONDARY))
                                    .child("DUPLICATES:"),
                            )
                            .child(policy_btn(
                                "anki-pol-skip",
                                "Skip Existing",
                                AnkiDuplicatePolicy::Skip,
                                st.duplicate_policy,
                                cx,
                            ))
                            .child(policy_btn(
                                "anki-pol-upd",
                                "Update Content",
                                AnkiDuplicatePolicy::Update,
                                st.duplicate_policy,
                                cx,
                            ))
                            .child(policy_btn(
                                "anki-pol-copy",
                                "Import as Copy",
                                AnkiDuplicatePolicy::Copy,
                                st.duplicate_policy,
                                cx,
                            )),
                    )
                    .child(
                        div()
                            .id("anki-imp-sched")
                            .px(px(10.0))
                            .py(px(5.0))
                            .rounded(px(6.0))
                            .bg(if import_sched {
                                c(ACCENT_TINT)
                            } else {
                                c(BG_SURFACE_ALT)
                            })
                            .border_1()
                            .border_color(if import_sched {
                                c(ACCENT)
                            } else {
                                c(BORDER_DEFAULT)
                            })
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.anki_modal.import_scheduling =
                                    !this.anki_modal.import_scheduling;
                                cx.notify();
                            }))
                            .font_family(font_ui())
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(if import_sched {
                                c(ACCENT)
                            } else {
                                c(TEXT_SECONDARY)
                            })
                            .child(if import_sched {
                                "✓ Import Anki SM-2 Scheduling"
                            } else {
                                "Import Anki SM-2 Scheduling"
                            }),
                    ),
            );

            // Decks & subdeck hierarchy breakdown
            let mut deck_list = div()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .p(px(10.0))
                .rounded(px(8.0))
                .bg(c(BG_SURFACE_ALT))
                .border_1()
                .border_color(c(BORDER_SUBTLE));
            for (di, d) in preview.decks.iter().take(12).enumerate() {
                deck_list = deck_list.child(
                    div()
                        .id(SharedString::from(format!("anki-prev-deck-{di}")))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .min_w_0()
                                .child(icon("folder", 12.5, c(ACCENT)))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c(TEXT_PRIMARY))
                                        .child(d.full_name.clone()),
                                ),
                        )
                        .child(
                            div()
                                .font_family(FONT_MONO)
                                .text_xs()
                                .text_color(c(TEXT_MUTED))
                                .child(format!(
                                    "{} cards{}",
                                    d.card_count,
                                    if d.duplicate_count > 0 {
                                        format!(" · {} dup", d.duplicate_count)
                                    } else {
                                        String::new()
                                    }
                                )),
                        ),
                );
            }
            if preview.decks.len() > 12 {
                deck_list = deck_list.child(
                    div()
                        .text_xs()
                        .text_color(c(TEXT_MUTED))
                        .child(format!("+ {} more subdecks…", preview.decks.len() - 12)),
                );
            }
            col = col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .child(
                        div()
                            .font_family(font_ui())
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT_SECONDARY))
                            .child(format!("DECKS & SUBDECKS ({})", preview.decks.len())),
                    )
                    .child(deck_list),
            );

            // Sample rendered cards preview
            if !preview.sample_cards.is_empty() {
                let mut samples = div().flex().flex_col().gap(px(6.0));
                for (si, sc) in preview.sample_cards.iter().take(3).enumerate() {
                    samples = samples.child(
                        div()
                            .id(SharedString::from(format!("anki-sample-{si}")))
                            .p(px(9.0))
                            .rounded(px(7.0))
                            .bg(c(BG_SURFACE_ALT))
                            .border_1()
                            .border_color(c(BORDER_SUBTLE))
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .font_family(FONT_MONO)
                                            .text_size(px(10.5))
                                            .text_color(c(ACCENT))
                                            .child(sc.template_name.clone()),
                                    )
                                    .when(sc.image_count > 0 || sc.audio_count > 0, |this| {
                                        this.child(
                                            div()
                                                .font_family(FONT_MONO)
                                                .text_size(px(10.5))
                                                .text_color(c(TEXT_MUTED))
                                                .child(format!(
                                                    "{} img · {} audio",
                                                    sc.image_count, sc.audio_count
                                                )),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child(format!("Q: {}", sc.front_preview)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(c(TEXT_SECONDARY))
                                    .child(format!("A: {}", sc.back_preview)),
                            ),
                    );
                }
                col = col.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .child(
                            div()
                                .font_family(font_ui())
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(TEXT_SECONDARY))
                                .child("CARD PREVIEW"),
                        )
                        .child(samples),
                );
            }

            // Missing media & unsupported features warnings
            if !preview.missing_media.is_empty() {
                col = col.child(
                    div()
                        .p(px(10.0))
                        .rounded(px(8.0))
                        .bg(rgba(0xF59E0B_14))
                        .border_1()
                        .border_color(rgba(0xF59E0B_55))
                        .text_xs()
                        .text_color(c(WARN))
                        .child(format!(
                            "⚠ {} referenced media file(s) missing from archive: {}",
                            preview.missing_media.len(),
                            preview
                                .missing_media
                                .iter()
                                .take(6)
                                .cloned()
                                .collect::<Vec<_>>()
                                .join(", ")
                        )),
                );
            }
            if !preview.unsupported_features.is_empty() || preview.tts_directives_count > 0 {
                let mut notes = preview.unsupported_features.clone();
                if preview.tts_directives_count > 0 {
                    notes.push(format!(
                        "{} Anki {{tts}} directive(s) preserved as metadata",
                        preview.tts_directives_count
                    ));
                }
                col = col.child(
                    div()
                        .p(px(10.0))
                        .rounded(px(8.0))
                        .bg(c(BG_SURFACE_ALT))
                        .border_1()
                        .border_color(c(BORDER_SUBTLE))
                        .text_xs()
                        .text_color(c(TEXT_MUTED))
                        .child(format!("Notices: {}", notes.join(" · "))),
                );
            }

            col.into_any_element()
        } else {
            div().into_any_element()
        };

        let error_banner = st.error.as_ref().map(|err| {
            div()
                .p(px(10.0))
                .rounded(px(8.0))
                .bg(c(DANGER_TINT))
                .border_1()
                .border_color(c(DANGER_BORDER))
                .text_xs()
                .text_color(c(DANGER))
                .child(err.clone())
        });

        let footer: AnyElement = if st.report.is_some() {
            div()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(8.0))
                .child(lab_button(
                    "anki-rep-close",
                    "Close",
                    None,
                    BtnVariant::Secondary,
                    cx.listener(|this, _, _, cx| {
                        this.anki_modal.reset();
                        cx.notify();
                    }),
                ))
                .child(lab_button(
                    "anki-rep-open-fc",
                    "Open Flashcards",
                    Some("layers"),
                    BtnVariant::SolidAccent,
                    cx.listener(|this, _, _, cx| {
                        this.anki_modal.reset();
                        this.switch_nav(NavTab::Flashcards, cx);
                    }),
                ))
                .into_any_element()
        } else {
            let can_import = st.preview.is_some() && !st.loading_preview && !st.importing;
            let import_label = if st.importing {
                "Importing…".to_string()
            } else if let Some(ref p) = st.preview {
                format!("Import {} Card(s)", p.total_cards)
            } else {
                "Import".to_string()
            };
            div()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(8.0))
                .child(lab_button(
                    "anki-cancel",
                    "Cancel",
                    None,
                    BtnVariant::Secondary,
                    cx.listener(|this, _, _, cx| {
                        if !this.anki_modal.importing {
                            this.anki_modal.reset();
                            cx.notify();
                        }
                    }),
                ))
                .when(can_import || st.importing, |this| {
                    this.child(lab_button(
                        "anki-confirm-import",
                        import_label,
                        Some("upload"),
                        BtnVariant::SolidAccent,
                        cx.listener(|this, _, _, cx| {
                            this.anki_execute_import(cx);
                        }),
                    ))
                })
                .into_any_element()
        };

        Some(
            div()
                .id("anki-import-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .bg(rgba(0x000000_CC))
                .flex()
                .items_center()
                .justify_center()
                .p(px(24.0))
                .on_click(cx.listener(|this, _, _, cx| {
                    if !this.anki_modal.importing {
                        this.anki_modal.reset();
                        cx.notify();
                    }
                }))
                .child(
                    div()
                        .id("anki-import-dialog")
                        .w_full()
                        .max_w(px(680.0))
                        .max_h(px(640.0))
                        .rounded(px(12.0))
                        .bg(c(BG_SURFACE))
                        .border_1()
                        .border_color(c(BORDER_ACCENT))
                        .shadow(card_shadows())
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .on_click(|_, _, cx| cx.stop_propagation())
                        // Header
                        .child(
                            div()
                                .px(px(20.0))
                                .py(px(14.0))
                                .bg(c(BG_BUTTON_DARK))
                                .border_b_1()
                                .border_color(c(BORDER_SUBTLE))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(9.0))
                                        .child(icon("layers", 17.0, c(ACCENT)))
                                        .child(
                                            div()
                                                .font_family(font_display())
                                                .text_base()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(c(TEXT_PRIMARY))
                                                .child(if st.report.is_some() {
                                                    "ANKI IMPORT REPORT"
                                                } else {
                                                    "IMPORT ANKI DECK (.APKG)"
                                                }),
                                        ),
                                )
                                .child(lab_button(
                                    "anki-x-close",
                                    "",
                                    Some("x"),
                                    BtnVariant::Ghost,
                                    cx.listener(|this, _, _, cx| {
                                        if !this.anki_modal.importing {
                                            this.anki_modal.reset();
                                            cx.notify();
                                        }
                                    }),
                                )),
                        )
                        // Scrollable content body
                        .child(
                            div()
                                .flex_1()
                                .min_h(px(120.0))
                                .overflow_y_scrollbar_isolated()
                                .child(
                                    div()
                                        .p(px(20.0))
                                        .flex()
                                        .flex_col()
                                        .gap(px(12.0))
                                        .when_some(error_banner, |this, eb| this.child(eb))
                                        .child(body_content),
                                ),
                        )
                        // Footer
                        .child(
                            div()
                                .px(px(20.0))
                                .py(px(13.0))
                                .bg(c(BG_SURFACE_ALT))
                                .border_t_1()
                                .border_color(c(BORDER_SUBTLE))
                                .child(footer),
                        ),
                )
                .into_any_element(),
        )
    }
}
