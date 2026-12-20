use std::sync::mpsc::Sender;

use arabizer_core::arabic::shape_and_reverse_rtl;
use arabizer_core::qa::wrap_arabic_lines;
use eframe::egui::{
    self, Align, Button, Color32, Frame, Grid, Layout, Margin, RichText, Rounding, ScrollArea,
    Slider, Stroke, TextEdit,
};

use crate::state::{AppState, WorkerTask};
use crate::theme::{ar, ACCENT, BG_CARD, TEXT_MUTED};

pub fn render(ui: &mut egui::Ui, state: &mut AppState, tx: &Sender<WorkerTask>) {
    ScrollArea::vertical()
        .id_salt("settings_view_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 14.0;
            render_storage_settings_card(ui, state, tx);
            render_shaper_tester_card(ui, state);
            render_activity_logs_card(ui, state);
            render_about_card(ui);
        });
}

fn card(ui: &mut egui::Ui, title: &str, add_contents: impl FnOnce(&mut egui::Ui)) {
    Frame::none()
        .fill(BG_CARD)
        .rounding(Rounding::same(8.0))
        .inner_margin(Margin::same(16.0))
        .stroke(Stroke::new(1.0, Color32::from_white_alpha(20)))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(ar(title)).size(15.0).strong().color(ACCENT));
            ui.add_space(8.0);
            add_contents(ui);
        });
}

fn render_storage_settings_card(
    ui: &mut egui::Ui,
    state: &mut AppState,
    tx: &Sender<WorkerTask>,
) {
    card(ui, "المسارات والتخزين", |ui| {
        Grid::new("settings_paths_grid")
            .num_columns(2)
            .spacing([12.0, 10.0])
            .show(ui, |ui| {
                ui.label(RichText::new(ar("مسار قاعدة البيانات")).color(TEXT_MUTED));
                ui.add(
                    TextEdit::singleline(&mut state.settings.db_path)
                        .desired_width(f32::INFINITY)
                        .hint_text("data/arabizer.db"),
                );
                ui.end_row();

                ui.label(RichText::new(ar("مجلد النسخ الاحتياطي")).color(TEXT_MUTED));
                ui.add(
                    TextEdit::singleline(&mut state.settings.backup_dir)
                        .desired_width(f32::INFINITY)
                        .hint_text("data/backups"),
                );
                ui.end_row();
            });

        ui.add_space(10.0);

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let save_btn = Button::new(
                RichText::new(ar("حفظ الإعدادات"))
                    .strong()
                    .color(Color32::from_rgb(0x0b, 0x11, 0x17)),
            )
            .fill(ACCENT)
            .rounding(Rounding::same(6.0));

            if ui.add(save_btn).clicked() {
                match state.settings.save() {
                    Ok(()) => {
                        let _ = tx.send(WorkerTask::UpdateSettings(state.settings.clone()));
                        state.last_notice = Some("تم حفظ المسارات بنجاح.".to_string());
                        state.push_log("Settings saved successfully.");
                    }
                    Err(err) => {
                        state.last_error = Some(format!("Failed to save settings: {err}"));
                        state.push_log(format!("Failed to save settings: {err}"));
                    }
                }
            }
        });
    });
}

fn render_shaper_tester_card(ui: &mut egui::Ui, state: &mut AppState) {
    card(ui, "مختبر تشكيل وعكس النص العربي (RTL)", |ui| {
        ui.add(
            TextEdit::multiline(&mut state.shaper_test_input)
                .desired_rows(3)
                .desired_width(f32::INFINITY)
                .hint_text("اكتب نصاً عربياً لاختبار التشكيل والتفاف الأسطر..."),
        );

        ui.add_space(8.0);

        ui.horizontal(|ui| {
            ui.label(RichText::new(ar("عرض السطر:")).color(TEXT_MUTED));
            ui.add(Slider::new(&mut state.shaper_wrap_width, 20..=100).suffix(" ch"));
        });

        ui.add_space(8.0);

        let wrapped = wrap_arabic_lines(&state.shaper_test_input, state.shaper_wrap_width);
        let wrapped_lines: Vec<&str> = wrapped.lines().collect();

        Frame::none()
            .fill(Color32::from_black_alpha(60))
            .rounding(Rounding::same(6.0))
            .inner_margin(Margin::same(10.0))
            .stroke(Stroke::new(1.0, Color32::from_white_alpha(20)))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(format!("{} ({})", ar("نتيجة العرض في المحركات القديمة"), wrapped_lines.len()))
                        .small()
                        .strong()
                        .color(TEXT_MUTED),
                );
                ui.add_space(4.0);

                if wrapped_lines.is_empty() {
                    ui.label(RichText::new("(empty)").italics().color(TEXT_MUTED));
                } else {
                    for (idx, line) in wrapped_lines.iter().enumerate() {
                        let shaped = shape_and_reverse_rtl(line);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("{:>2}:", idx + 1))
                                    .monospace()
                                    .color(TEXT_MUTED),
                            );
                            ui.label(RichText::new(shaped).size(14.5));
                        });
                    }
                }
            });
    });
}

fn render_activity_logs_card(ui: &mut egui::Ui, state: &mut AppState) {
    card(ui, "سجل النشاط", |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{} entries", state.logs.len()))
                    .small()
                    .color(TEXT_MUTED),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(!state.logs.is_empty(), Button::new(ar("مسح السجل")))
                    .clicked()
                {
                    state.logs.clear();
                }
            });
        });

        ui.add_space(6.0);

        Frame::none()
            .fill(Color32::from_black_alpha(60))
            .rounding(Rounding::same(6.0))
            .inner_margin(Margin::same(8.0))
            .stroke(Stroke::new(1.0, Color32::from_white_alpha(20)))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ScrollArea::vertical()
                    .id_salt("activity_logs_scroll")
                    .max_height(190.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if state.logs.is_empty() {
                            ui.label(
                                RichText::new(ar("لا توجد عمليات مسجّلة بعد."))
                                    .italics()
                                    .color(TEXT_MUTED),
                            );
                        } else {
                            let total = state.logs.len();
                            for (rev_idx, entry) in state.logs.iter().rev().enumerate() {
                                let num = total - rev_idx;
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(format!("[{num:>3}]"))
                                            .monospace()
                                            .small()
                                            .color(TEXT_MUTED),
                                    );
                                    ui.label(RichText::new(entry).small());
                                });
                            }
                        }
                    });
            });
    });
}

fn render_about_card(ui: &mut egui::Ui) {
    card(ui, "حول التطبيق", |ui| {
        ui.label(
            RichText::new("ArabizerRS v2.1 — Clean-room Rust game localization desktop app")
                .strong(),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(ar("تطبيق تعريب الألعاب ومعالجة النصوص العربية لنظام Windows."))
                .small()
                .color(TEXT_MUTED),
        );
    });
}
