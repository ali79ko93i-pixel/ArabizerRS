use std::sync::mpsc::Sender;

use eframe::egui::{
    self, Color32, Frame, Margin, ProgressBar, RichText, Rounding, ScrollArea, Sense, Stroke,
    TextEdit, Vec2,
};

use crate::state::{AppState, AppTab, WorkerTask};
use crate::theme::{ar, ACCENT, BG_CARD, DANGER, SUCCESS, TEXT_MUTED, WARNING};

pub fn render(ui: &mut egui::Ui, state: &mut AppState, tx: &Sender<WorkerTask>) {
    let available_width = ui.available_width();
    let wide_layout = available_width >= 820.0;

    if wide_layout {
        ui.horizontal_top(|ui| {
            let list_width = (available_width * 0.29).clamp(230.0, 310.0);
            ui.allocate_ui_with_layout(
                Vec2::new(list_width, ui.available_height()),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    render_project_list(ui, state, tx, ui.available_height());
                },
            );

            ui.add_space(12.0);

            ui.vertical(|ui| {
                ScrollArea::vertical()
                    .id_salt("projects_dashboard_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        render_dashboard(ui, state, tx);
                    });
            });
        });
    } else {
        ScrollArea::vertical()
            .id_salt("projects_narrow_scroll")
            .show(ui, |ui| {
                render_project_list(ui, state, tx, 220.0);
                ui.add_space(12.0);
                render_dashboard(ui, state, tx);
            });
    }
}

fn render_project_list(
    ui: &mut egui::Ui,
    state: &mut AppState,
    tx: &Sender<WorkerTask>,
    max_height: f32,
) {
    Frame::none()
        .fill(BG_CARD)
        .rounding(Rounding::same(10.0))
        .stroke(Stroke::new(1.0, Color32::from_white_alpha(20)))
        .inner_margin(Margin::same(12.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(ar("المشاريع")).strong().size(15.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(!state.busy, egui::Button::new("↻").small())
                        .on_hover_text(ar("تحديث القائمة"))
                        .clicked()
                    {
                        let _ = tx.send(WorkerTask::LoadProjects);
                    }
                    ui.label(
                        RichText::new(format!("{}", state.projects.len()))
                            .small()
                            .color(TEXT_MUTED),
                    );
                });
            });

            ui.add_space(8.0);

            if state.projects.is_empty() {
                ui.label(
                    RichText::new(ar("لا توجد مشاريع بعد. أضف لعبة من الرئيسية."))
                        .color(TEXT_MUTED)
                        .italics(),
                );
                return;
            }

            let mut newly_selected = None;

            ScrollArea::vertical()
                .id_salt("projects_list_scroll")
                .max_height((max_height - 64.0).max(120.0))
                .show(ui, |ui| {
                    for project in &state.projects {
                        let is_selected = state.selected_project_id == Some(project.id);
                        let fill = if is_selected {
                            ACCENT.linear_multiply(0.18)
                        } else {
                            Color32::from_white_alpha(8)
                        };
                        let border = if is_selected {
                            Stroke::new(1.5, ACCENT)
                        } else {
                            Stroke::new(1.0, Color32::from_white_alpha(18))
                        };

                        let card = Frame::none()
                            .fill(fill)
                            .rounding(Rounding::same(8.0))
                            .stroke(border)
                            .inner_margin(Margin::same(10.0))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(&project.name).strong().size(14.0));
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            render_badge(ui, project.engine_id.as_str(), ACCENT);
                                        },
                                    );
                                });
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(&project.game_path)
                                        .small()
                                        .color(TEXT_MUTED),
                                );
                            });

                        let response = card.response.interact(Sense::click());
                        if response.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if response.clicked() && !is_selected {
                            newly_selected = Some(project.id);
                        }

                        ui.add_space(6.0);
                    }
                });

            if let Some(project_id) = newly_selected {
                state.selected_project_id = Some(project_id);
                state.qa_report.clear();
                state.editor_drafts.clear();
                let _ = tx.send(WorkerTask::LoadProjectData { project_id });
            }
        });
}

fn render_dashboard(ui: &mut egui::Ui, state: &mut AppState, tx: &Sender<WorkerTask>) {
    let selected_project = state.selected_project_id.and_then(|id| {
        state.projects.iter().find(|p| p.id == id).map(|p| {
            (
                p.id,
                p.name.clone(),
                p.engine_id.as_str().to_string(),
                p.game_path.clone(),
                p.needs_arabic_shaping,
            )
        })
    });

    let Some((project_id, project_name, engine_label, game_path, shape_rtl)) = selected_project
    else {
        Frame::none()
            .fill(BG_CARD)
            .rounding(Rounding::same(10.0))
            .stroke(Stroke::new(1.0, Color32::from_white_alpha(20)))
            .inner_margin(Margin::same(24.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(ar("اختر مشروعاً لعرض لوحة التحكم والإحصائيات"))
                            .size(15.0)
                            .color(TEXT_MUTED),
                    );
                });
            });
        return;
    };

    // Project header
    Frame::none()
        .fill(BG_CARD)
        .rounding(Rounding::same(10.0))
        .stroke(Stroke::new(1.0, Color32::from_white_alpha(20)))
        .inner_margin(Margin::same(14.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&project_name).strong().size(18.0));
                        ui.add_space(6.0);
                        render_badge(ui, &engine_label, ACCENT);
                    });
                    ui.add_space(2.0);
                    ui.label(RichText::new(&game_path).small().color(TEXT_MUTED));
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if state.busy {
                        ui.spinner();
                    }
                });
            });
        });

    ui.add_space(10.0);

    // 5 KPI cards
    let total = state.stats.total;
    let translated = state.stats.translated;
    let approved = state.stats.approved;
    let flagged = state.stats.flagged;
    let pending = state.stats.pending;

    ui.columns(5, |cols| {
        render_kpi_card(&mut cols[0], "الإجمالي", total, ACCENT);
        render_kpi_card(&mut cols[1], "مترجم", translated, SUCCESS);
        render_kpi_card(&mut cols[2], "معتمد", approved, SUCCESS);
        render_kpi_card(
            &mut cols[3],
            "يحتاج مراجعة",
            flagged,
            if flagged > 0 { DANGER } else { TEXT_MUTED },
        );
        render_kpi_card(
            &mut cols[4],
            "قيد الانتظار",
            pending,
            if pending > 0 { WARNING } else { TEXT_MUTED },
        );
    });

    ui.add_space(10.0);

    // Progress bar
    let done = (translated + approved).min(total.max(0));
    let progress = if total > 0 {
        (done as f32 / total as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };

    Frame::none()
        .fill(BG_CARD)
        .rounding(Rounding::same(10.0))
        .stroke(Stroke::new(1.0, Color32::from_white_alpha(20)))
        .inner_margin(Margin::same(12.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(ar("نسبة إنجاز التعريب")).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{done} / {total} ({:.1}%)", progress * 100.0))
                            .small()
                            .color(TEXT_MUTED),
                    );
                });
            });
            ui.add_space(6.0);
            ui.add(
                ProgressBar::new(progress)
                    .fill(ACCENT)
                    .rounding(Rounding::same(6.0))
                    .desired_width(ui.available_width())
                    .text(format!("{:.1}%", progress * 100.0)),
            );
        });

    ui.add_space(10.0);

    // Action toolbar
    Frame::none()
        .fill(BG_CARD)
        .rounding(Rounding::same(10.0))
        .stroke(Stroke::new(1.0, Color32::from_white_alpha(20)))
        .inner_margin(Margin::same(12.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(ar("إجراءات المشروع")).strong());
            ui.add_space(8.0);

            ui.add_enabled_ui(!state.busy, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button(RichText::new(ar("إعادة الاستخراج")))
                        .clicked()
                    {
                        let _ = tx.send(WorkerTask::CreateOrExtract {
                            game_dir: game_path.clone(),
                            name: Some(project_name.clone()),
                            shape_rtl,
                        });
                    }

                    if ui
                        .button(RichText::new(ar("ترجمة دفعة تلقائياً")))
                        .clicked()
                    {
                        let _ = tx.send(WorkerTask::TranslatePending {
                            project_id,
                            limit: state.settings.batch_limit,
                        });
                    }

                    if ui.button(RichText::new(ar("فتح المحرر"))).clicked() {
                        state.active_tab = AppTab::Editor;
                        state.editor_offset = 0;
                        let _ = tx.send(WorkerTask::SearchEntries {
                            project_id,
                            query: state.editor_query.clone(),
                            status: state.editor_status.clone(),
                            offset: 0,
                            limit: state.editor_limit,
                        });
                    }

                    if ui.button(RichText::new(ar("فحص الجودة"))).clicked() {
                        let _ = tx.send(WorkerTask::RunQa { project_id });
                    }

                    if ui
                        .button(RichText::new(ar("حقن التعريب في اللعبة")).color(SUCCESS))
                        .clicked()
                    {
                        let _ = tx.send(WorkerTask::ApplyPatch { project_id });
                    }

                    if ui
                        .button(RichText::new(ar("استعادة النسخة الأصلية")).color(WARNING))
                        .clicked()
                    {
                        let _ = tx.send(WorkerTask::RestoreBackup { project_id });
                    }
                });

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    ui.label(RichText::new(ar("مسار JSON:")).color(TEXT_MUTED));
                    let input_width = (ui.available_width() - 250.0).max(120.0);
                    ui.add_sized(
                        Vec2::new(input_width, 26.0),
                        TextEdit::singleline(&mut state.export_path),
                    );
                    ui.checkbox(&mut state.export_only_approved, ar("المعتمد فقط"));
                    if ui.button(RichText::new(ar("تصدير JSON"))).clicked() {
                        let _ = tx.send(WorkerTask::ExportJson {
                            project_id,
                            out_path: state.export_path.clone(),
                            only_approved: state.export_only_approved,
                        });
                    }
                });
            });
        });

    if !state.qa_report.is_empty() {
        ui.add_space(10.0);
        Frame::none()
            .fill(BG_CARD)
            .rounding(Rounding::same(10.0))
            .stroke(Stroke::new(1.0, WARNING.linear_multiply(0.5)))
            .inner_margin(Margin::same(12.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(format!(
                        "{} ({})",
                        ar("تقرير فحص الجودة"),
                        state.qa_report.len()
                    ))
                    .strong()
                    .color(WARNING),
                );
                ui.add_space(6.0);
                ScrollArea::vertical()
                    .id_salt("qa_report_scroll")
                    .max_height(180.0)
                    .show(ui, |ui| {
                        for line in &state.qa_report {
                            ui.label(RichText::new(line).monospace().size(12.0));
                        }
                    });
            });
    }
}

fn render_kpi_card(ui: &mut egui::Ui, label: &str, value: i64, accent: Color32) {
    Frame::none()
        .fill(BG_CARD)
        .rounding(Rounding::same(8.0))
        .stroke(Stroke::new(1.0, Color32::from_white_alpha(20)))
        .inner_margin(Margin::same(10.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(ar(label)).small().color(TEXT_MUTED));
                ui.add_space(4.0);
                ui.label(RichText::new(value.to_string()).strong().size(20.0).color(accent));
            });
        });
}

fn render_badge(ui: &mut egui::Ui, text: &str, color: Color32) {
    Frame::none()
        .fill(color.linear_multiply(0.2))
        .rounding(Rounding::same(4.0))
        .stroke(Stroke::new(1.0, color.linear_multiply(0.6)))
        .inner_margin(Margin::symmetric(6.0, 2.0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).small().color(color).strong());
        });
}
