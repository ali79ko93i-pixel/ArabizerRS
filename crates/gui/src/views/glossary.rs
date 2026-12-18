use std::sync::mpsc::Sender;

use eframe::egui::{self, Align, Color32, Frame, Grid, Layout, Margin, RichText, Rounding, ScrollArea, Stroke, TextEdit, Vec2};

use crate::state::{AppState, WorkerTask};
use crate::theme::{ar, ACCENT, BG_CARD, DANGER, SUCCESS, TEXT_MUTED};

pub fn render(ui: &mut egui::Ui, state: &mut AppState, tx: &Sender<WorkerTask>) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 14.0;

        ui.horizontal(|ui| {
            ui.label(RichText::new(ar("القاموس والمصطلحات")).size(20.0).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{} terms", state.glossary.len()))
                        .size(13.0)
                        .color(TEXT_MUTED),
                );
            });
        });

        render_add_term_card(ui, state, tx);

        Frame::none()
            .fill(BG_CARD)
            .rounding(Rounding::same(8.0))
            .inner_margin(Margin::symmetric(12.0, 8.0))
            .stroke(Stroke::new(1.0, Color32::from_white_alpha(20)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(ar("تصفية:")).color(TEXT_MUTED));
                    ui.add(
                        TextEdit::singleline(&mut state.glossary_filter)
                            .hint_text("Filter source, target, or category...")
                            .desired_width(f32::INFINITY),
                    );
                    if !state.glossary_filter.is_empty() && ui.small_button("X").clicked() {
                        state.glossary_filter.clear();
                    }
                });
            });

        let query = state.glossary_filter.trim().to_lowercase();
        let filtered_indices: Vec<usize> = state
            .glossary
            .iter()
            .enumerate()
            .filter(|(_, term)| {
                if query.is_empty() {
                    return true;
                }
                term.source_term.to_lowercase().contains(&query)
                    || term.target_term.to_lowercase().contains(&query)
                    || term.category.to_lowercase().contains(&query)
            })
            .map(|(idx, _)| idx)
            .collect();

        if state.glossary.is_empty() {
            render_empty_state(ui, &ar("لا توجد مصطلحات بعد. أضف مصطلحاً أعلاه."));
        } else if filtered_indices.is_empty() {
            render_empty_state(ui, &ar("لا توجد نتائج مطابقة للبحث."));
        } else {
            render_glossary_table(ui, state, tx, &filtered_indices);
        }
    });
}

fn render_add_term_card(ui: &mut egui::Ui, state: &mut AppState, tx: &Sender<WorkerTask>) {
    Frame::none()
        .fill(BG_CARD)
        .rounding(Rounding::same(8.0))
        .inner_margin(Margin::same(14.0))
        .stroke(Stroke::new(1.0, Color32::from_white_alpha(24)))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 10.0;

                ui.label(
                    RichText::new(ar("إضافة مصطلح جديد"))
                        .size(15.0)
                        .strong()
                        .color(ACCENT),
                );

                ui.columns(3, |cols| {
                    cols[0].vertical(|ui| {
                        ui.label(RichText::new(ar("المصدر")).size(12.0).color(TEXT_MUTED));
                        ui.add(
                            TextEdit::singleline(&mut state.new_glossary_source)
                                .hint_text("HP")
                                .desired_width(f32::INFINITY),
                        );
                    });

                    cols[1].vertical(|ui| {
                        ui.label(RichText::new(ar("الترجمة")).size(12.0).color(TEXT_MUTED));
                        ui.add(
                            TextEdit::singleline(&mut state.new_glossary_target)
                                .hint_text("نقاط الصحة")
                                .desired_width(f32::INFINITY),
                        );
                    });

                    cols[2].vertical(|ui| {
                        ui.label(RichText::new(ar("الفئة")).size(12.0).color(TEXT_MUTED));
                        ui.add(
                            TextEdit::singleline(&mut state.new_glossary_category)
                                .hint_text("term / UI / Lore")
                                .desired_width(f32::INFINITY),
                        );
                    });
                });

                ui.horizontal(|ui| {
                    ui.checkbox(&mut state.new_glossary_locked, ar("مقفل (إلزامي)"));
                    ui.add_space(12.0);
                    ui.checkbox(&mut state.new_glossary_global, ar("عام لكل المشاريع"));

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let can_add = !state.busy
                            && !state.new_glossary_source.trim().is_empty()
                            && !state.new_glossary_target.trim().is_empty();

                        let add_btn = egui::Button::new(
                            RichText::new(ar("إضافة مصطلح"))
                                .color(Color32::from_rgb(0x0b, 0x11, 0x17))
                                .strong(),
                        )
                        .fill(if can_add { ACCENT } else { Color32::from_gray(70) })
                        .rounding(Rounding::same(6.0))
                        .min_size(Vec2::new(125.0, 30.0));

                        if ui.add_enabled(can_add, add_btn).clicked() {
                            let project_id = if state.new_glossary_global {
                                None
                            } else {
                                state.selected_project_id
                            };
                            let _ = tx.send(WorkerTask::SaveGlossaryTerm {
                                project_id,
                                source_term: state.new_glossary_source.trim().to_string(),
                                target_term: state.new_glossary_target.trim().to_string(),
                                category: state.new_glossary_category.trim().to_string(),
                                locked: state.new_glossary_locked,
                            });
                        }
                    });
                });
            });
        });
}

fn render_glossary_table(
    ui: &mut egui::Ui,
    state: &AppState,
    tx: &Sender<WorkerTask>,
    filtered_indices: &[usize],
) {
    Frame::none()
        .fill(BG_CARD)
        .rounding(Rounding::same(8.0))
        .inner_margin(Margin::same(12.0))
        .stroke(Stroke::new(1.0, Color32::from_white_alpha(20)))
        .show(ui, |ui| {
            ScrollArea::vertical()
                .id_salt("glossary_table_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    Grid::new("glossary_terms_grid")
                        .num_columns(6)
                        .striped(true)
                        .spacing([14.0, 10.0])
                        .min_col_width(60.0)
                        .show(ui, |ui| {
                            ui.label(RichText::new(ar("المصدر")).strong().color(TEXT_MUTED));
                            ui.label(RichText::new(ar("الترجمة")).strong().color(TEXT_MUTED));
                            ui.label(RichText::new(ar("الفئة")).strong().color(TEXT_MUTED));
                            ui.label(RichText::new(ar("الحالة")).strong().color(TEXT_MUTED));
                            ui.label(RichText::new(ar("النطاق")).strong().color(TEXT_MUTED));
                            ui.label(RichText::new(ar("إجراء")).strong().color(TEXT_MUTED));
                            ui.end_row();

                            for &idx in filtered_indices {
                                let term = &state.glossary[idx];
                                ui.label(RichText::new(&term.source_term).strong());
                                ui.label(RichText::new(ar(&term.target_term)));
                                let cat = if term.category.trim().is_empty() {
                                    "-"
                                } else {
                                    term.category.as_str()
                                };
                                ui.label(RichText::new(cat).color(TEXT_MUTED));

                                if term.locked {
                                    render_badge(ui, "Locked", SUCCESS);
                                } else {
                                    render_badge(ui, "Unlocked", TEXT_MUTED);
                                }

                                if term.project_id.is_none() {
                                    render_badge(ui, "Global", ACCENT);
                                } else {
                                    render_badge(ui, "Project", TEXT_MUTED);
                                }

                                let del_btn = egui::Button::new(
                                    RichText::new(ar("حذف")).size(12.0).color(Color32::WHITE),
                                )
                                .fill(DANGER)
                                .rounding(Rounding::same(5.0));

                                if ui.add_enabled(!state.busy, del_btn).clicked() {
                                    let _ = tx.send(WorkerTask::DeleteGlossaryTerm {
                                        id: term.id,
                                        project_id: state.selected_project_id,
                                    });
                                }

                                ui.end_row();
                            }
                        });
                });
        });
}

fn render_badge(ui: &mut egui::Ui, label: &str, color: Color32) {
    let bg = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 30);
    Frame::none()
        .fill(bg)
        .rounding(Rounding::same(4.0))
        .inner_margin(Margin::symmetric(8.0, 2.0))
        .stroke(Stroke::new(1.0, color))
        .show(ui, |ui| {
            ui.label(RichText::new(label).size(11.5).strong().color(color));
        });
}

fn render_empty_state(ui: &mut egui::Ui, message: &str) {
    Frame::none()
        .fill(BG_CARD)
        .rounding(Rounding::same(8.0))
        .inner_margin(Margin::same(24.0))
        .show(ui, |ui| {
            ui.centered_and_justified(|ui| {
                ui.label(RichText::new(message).size(14.0).color(TEXT_MUTED));
            });
        });
}
