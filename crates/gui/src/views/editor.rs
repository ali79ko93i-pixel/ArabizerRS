use std::sync::mpsc::Sender;

use arabizer_core::models::TranslationStatus;
use eframe::egui::{
    self, Color32, ComboBox, Frame, Key, Margin, RichText, Rounding, ScrollArea, Stroke, TextEdit,
};

use crate::state::{AppState, WorkerTask};
use crate::theme::{ar, ACCENT, BG_CARD, DANGER, SUCCESS, TEXT_MUTED, WARNING};

pub fn render(ui: &mut egui::Ui, state: &mut AppState, tx: &Sender<WorkerTask>) {
    let Some(project_id) = state.selected_project_id else {
        ui.centered_and_justified(|ui| {
            Frame::none()
                .fill(BG_CARD)
                .rounding(Rounding::same(10.0))
                .inner_margin(Margin::same(24.0))
                .stroke(Stroke::new(1.0, Color32::from_white_alpha(24)))
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new(ar("لم يتم اختيار مشروع")).size(18.0).strong());
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(ar("اختر مشروعاً من صفحة المشاريع للبدء بالتحرير."))
                                .color(TEXT_MUTED),
                        );
                    });
                });
        });
        return;
    };

    let limit = state.editor_limit.max(1);
    let mut trigger_search = false;

    Frame::none()
        .fill(BG_CARD)
        .rounding(Rounding::same(8.0))
        .inner_margin(Margin::same(10.0))
        .stroke(Stroke::new(1.0, Color32::from_white_alpha(20)))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let search_resp = ui.add(
                    TextEdit::singleline(&mut state.editor_query)
                        .hint_text("Search text or key...")
                        .desired_width(280.0),
                );
                if search_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    state.editor_offset = 0;
                    trigger_search = true;
                }

                let status_label = status_filter_label(&state.editor_status);
                ComboBox::from_id_salt("editor_status_filter")
                    .selected_text(ar(status_label))
                    .width(135.0)
                    .show_ui(ui, |ui| {
                        for (value, label) in [
                            ("", "الكل"),
                            ("pending", "قيد الانتظار"),
                            ("translated", "مترجم"),
                            ("flagged", "يحتاج مراجعة"),
                            ("approved", "معتمد"),
                        ] {
                            if ui
                                .selectable_value(
                                    &mut state.editor_status,
                                    value.to_string(),
                                    ar(label),
                                )
                                .changed()
                            {
                                state.editor_offset = 0;
                                trigger_search = true;
                            }
                        }
                    });

                let search_btn = egui::Button::new(
                    RichText::new(ar("بحث"))
                        .color(Color32::from_rgb(0x0b, 0x11, 0x17))
                        .strong(),
                )
                .fill(ACCENT);
                if ui.add_enabled(!state.busy, search_btn).clicked() {
                    state.editor_offset = 0;
                    trigger_search = true;
                }
            });
        });

    ui.add_space(8.0);

    let count = state.editor_entries.len() as i64;
    let start = state.editor_offset;
    let end = start + count;
    let has_prev = start > 0;
    let has_next = end < state.editor_total;

    ui.horizontal(|ui| {
        if ui
            .add_enabled(has_prev && !state.busy, egui::Button::new(ar("السابق")))
            .clicked()
        {
            state.editor_offset = (start - limit).max(0);
            trigger_search = true;
        }

        if ui
            .add_enabled(has_next && !state.busy, egui::Button::new(ar("التالي")))
            .clicked()
        {
            state.editor_offset = start + limit;
            trigger_search = true;
        }

        ui.add_space(8.0);
        ui.label(
            RichText::new(format!("{start}..{end} / {}", state.editor_total))
                .color(TEXT_MUTED)
                .small(),
        );
    });

    if trigger_search {
        let _ = tx.send(WorkerTask::SearchEntries {
            project_id,
            query: state.editor_query.clone(),
            status: state.editor_status.clone(),
            offset: state.editor_offset,
            limit,
        });
    }

    ui.add_space(8.0);

    if state.editor_entries.is_empty() {
        ui.centered_and_justified(|ui| {
            ui.label(
                RichText::new(ar("اضغط بحث لعرض نصوص المشروع."))
                    .color(TEXT_MUTED),
            );
        });
        return;
    }

    let style_profile = state.settings.style_profile.clone();

    ScrollArea::vertical()
        .id_salt("editor_entries_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for item in &state.editor_entries {
                Frame::none()
                    .fill(BG_CARD)
                    .rounding(Rounding::same(8.0))
                    .inner_margin(Margin::same(12.0))
                    .stroke(Stroke::new(1.0, Color32::from_white_alpha(20)))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(format!("#{}", item.source_id))
                                    .color(ACCENT)
                                    .monospace()
                                    .strong(),
                            );

                            if let Some(key) = item.key.as_deref() {
                                ui.label(RichText::new(key).color(TEXT_MUTED).small());
                            }

                            let (status_text, status_color) = status_badge(&item.status);
                            render_badge(ui, status_text, status_color);
                        });

                        ui.add_space(6.0);
                        ui.label(RichText::new(ar("النص الأصلي")).color(TEXT_MUTED).small());
                        ui.add(
                            egui::Label::new(RichText::new(&item.original_text).size(14.0))
                                .selectable(true)
                                .wrap(),
                        );

                        if let Some(ctx) = item.context.as_deref() {
                            if !ctx.trim().is_empty() {
                                ui.label(
                                    RichText::new(format!("Context: {ctx}"))
                                        .small()
                                        .color(TEXT_MUTED),
                                );
                            }
                        }

                        ui.add_space(6.0);
                        ui.label(RichText::new(ar("الترجمة العربية")).color(TEXT_MUTED).small());

                        let draft = state
                            .editor_drafts
                            .entry(item.source_id)
                            .or_insert_with(|| item.translated_text.clone().unwrap_or_default());

                        ui.add(
                            TextEdit::multiline(draft)
                                .desired_width(f32::INFINITY)
                                .desired_rows(2)
                                .hint_text("Arabic translation..."),
                        );

                        if !draft.is_empty() {
                            ui.add_space(3.0);
                            ui.label(RichText::new(ar(draft)).color(TEXT_MUTED).size(13.0));
                        }

                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            let save_btn = egui::Button::new(
                                RichText::new(ar("حفظ"))
                                    .color(Color32::from_rgb(0x0b, 0x11, 0x17))
                                    .strong(),
                            )
                            .fill(ACCENT);
                            if ui.add_enabled(!state.busy, save_btn).clicked() {
                                let _ = tx.send(WorkerTask::SaveTranslation {
                                    project_id,
                                    source_text_id: item.source_id,
                                    original_text: item.original_text.clone(),
                                    translated_text: draft.clone(),
                                    status: TranslationStatus::Translated,
                                    style_profile: style_profile.clone(),
                                });
                            }

                            let approve_btn = egui::Button::new(
                                RichText::new(ar("اعتماد"))
                                    .color(Color32::WHITE)
                                    .strong(),
                            )
                            .fill(SUCCESS);
                            if ui.add_enabled(!state.busy, approve_btn).clicked() {
                                let _ = tx.send(WorkerTask::SaveTranslation {
                                    project_id,
                                    source_text_id: item.source_id,
                                    original_text: item.original_text.clone(),
                                    translated_text: draft.clone(),
                                    status: TranslationStatus::Approved,
                                    style_profile: style_profile.clone(),
                                });
                            }
                        });
                    });

                ui.add_space(8.0);
            }
        });
}

fn status_filter_label(value: &str) -> &'static str {
    match value {
        "pending" => "قيد الانتظار",
        "translated" => "مترجم",
        "flagged" => "يحتاج مراجعة",
        "approved" => "معتمد",
        _ => "الكل",
    }
}

fn status_badge(status: &str) -> (&'static str, Color32) {
    match status.to_lowercase().as_str() {
        "translated" => ("Translated", ACCENT),
        "flagged" => ("Flagged", DANGER),
        "approved" => ("Approved", SUCCESS),
        _ => ("Pending", WARNING),
    }
}

fn render_badge(ui: &mut egui::Ui, label: &str, color: Color32) {
    Frame::none()
        .fill(color.linear_multiply(0.18))
        .rounding(Rounding::same(4.0))
        .inner_margin(Margin::symmetric(6.0, 2.0))
        .stroke(Stroke::new(1.0, color.linear_multiply(0.5)))
        .show(ui, |ui| {
            ui.label(RichText::new(label).color(color).small().strong());
        });
}
