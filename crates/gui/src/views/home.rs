use std::sync::mpsc::Sender;

use eframe::egui::{self, Color32, Frame, Margin, RichText, Rounding, ScrollArea, Stroke, TextEdit};

use crate::state::{AppState, AppTab, WorkerTask};
use crate::theme::{ar, ACCENT, BG_CARD, SUCCESS, TEXT_MUTED};

pub fn render(ui: &mut egui::Ui, state: &mut AppState, tx: &Sender<WorkerTask>) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 14.0;
        render_header(ui, state, tx);
        render_manual_add_card(ui, state, tx);
        render_discovered_games_section(ui, state, tx);
    });
}

fn render_header(ui: &mut egui::Ui, state: &AppState, tx: &Sender<WorkerTask>) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.heading(
                RichText::new(ar("الرئيسية — مكتشف الألعاب"))
                    .size(22.0)
                    .strong(),
            );
            ui.label(
                RichText::new(ar(
                    "ابحث عن الألعاب المثبتة تلقائياً أو أضف مسار اللعبة يدوياً لبدء التعريب",
                ))
                .size(13.0)
                .color(TEXT_MUTED),
            );
        });

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let button_text = if state.busy {
                ar("جارٍ المسح...")
            } else {
                ar("مسح الألعاب المثبتة")
            };

            let scan_btn = egui::Button::new(
                RichText::new(button_text)
                    .size(14.0)
                    .strong()
                    .color(Color32::from_rgb(0x0b, 0x11, 0x17)),
            )
            .fill(ACCENT)
            .rounding(Rounding::same(8.0))
            .min_size(egui::vec2(170.0, 38.0));

            if ui.add_enabled(!state.busy, scan_btn).clicked() {
                let _ = tx.send(WorkerTask::ScanGames);
            }
        });
    });
}

fn render_manual_add_card(ui: &mut egui::Ui, state: &mut AppState, tx: &Sender<WorkerTask>) {
    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 10.0;

        ui.label(
            RichText::new(ar("إضافة سريعة عبر المسار اليدوي"))
                .size(15.0)
                .strong(),
        );

        ui.horizontal(|ui| {
            let input_width = (ui.available_width() - 195.0).max(180.0);
            ui.add(
                TextEdit::singleline(&mut state.manual_game_path)
                    .desired_width(input_width)
                    .hint_text(r"C:\Games\MyGame"),
            );

            let can_submit = !state.busy && !state.manual_game_path.trim().is_empty();
            let submit_btn = egui::Button::new(
                RichText::new(ar("استخراج وإضافة مشروع"))
                    .size(13.0)
                    .strong()
                    .color(Color32::WHITE),
            )
            .fill(SUCCESS)
            .rounding(Rounding::same(6.0))
            .min_size(egui::vec2(175.0, 32.0));

            if ui.add_enabled(can_submit, submit_btn).clicked() {
                let game_dir = state.manual_game_path.trim().to_string();
                let name = {
                    let t = state.manual_game_name.trim();
                    if t.is_empty() {
                        None
                    } else {
                        Some(t.to_string())
                    }
                };
                let _ = tx.send(WorkerTask::CreateOrExtract {
                    game_dir,
                    name,
                    shape_rtl: state.settings.shape_rtl,
                });
                state.active_tab = AppTab::Projects;
            }
        });

        ui.horizontal(|ui| {
            ui.label(RichText::new(ar("اسم المشروع (اختياري):")).color(TEXT_MUTED));
            ui.add(
                TextEdit::singleline(&mut state.manual_game_name)
                    .desired_width(220.0)
                    .hint_text("MyGame"),
            );
            ui.add_space(12.0);
            ui.checkbox(
                &mut state.settings.shape_rtl,
                ar("تشكيل وعكس النص العربي تلقائياً (RTL)"),
            );
        });
    });
}

fn render_discovered_games_section(
    ui: &mut egui::Ui,
    state: &mut AppState,
    tx: &Sender<WorkerTask>,
) {
    if state.discovered_games.is_empty() {
        render_empty_state(ui, state, tx);
        return;
    }

    let filter_query = state.scan_filter.trim().to_lowercase();
    let matching_indices: Vec<usize> = state
        .discovered_games
        .iter()
        .enumerate()
        .filter(|(_, game)| {
            if filter_query.is_empty() {
                return true;
            }
            let name = game.name.to_lowercase();
            let launcher = game.launcher.to_lowercase();
            let engine = game.engine.as_str().to_lowercase();
            let path = game.install_path.to_string_lossy().to_lowercase();
            name.contains(&filter_query)
                || launcher.contains(&filter_query)
                || engine.contains(&filter_query)
                || path.contains(&filter_query)
        })
        .map(|(idx, _)| idx)
        .collect();

    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!(
                "{} ({}/{})",
                ar("الألعاب المكتشفة"),
                matching_indices.len(),
                state.discovered_games.len()
            ))
            .size(15.0)
            .strong(),
        );

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if !state.scan_filter.is_empty() && ui.button("X").clicked() {
                state.scan_filter.clear();
            }

            ui.add(
                TextEdit::singleline(&mut state.scan_filter)
                    .desired_width(240.0)
                    .hint_text("Filter..."),
            );
        });
    });

    if matching_indices.is_empty() {
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                ui.add_space(16.0);
                ui.label(
                    RichText::new(ar("لا توجد نتائج مطابقة للبحث"))
                        .size(15.0)
                        .strong(),
                );
                ui.add_space(8.0);
                if ui.button(ar("مسح التصفية")).clicked() {
                    state.scan_filter.clear();
                }
                ui.add_space(16.0);
            });
        });
        return;
    }

    let mut selected_game: Option<(String, String)> = None;

    ScrollArea::vertical()
        .id_salt("home_discovered_games_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;

            for idx in matching_indices {
                let game = &state.discovered_games[idx];
                let path_str = game.install_path.to_string_lossy().to_string();

                card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());

                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(&game.name).size(15.0).strong());
                                render_launcher_badge(ui, &game.launcher);
                                render_engine_badge(ui, game.engine.as_str());
                            });

                            ui.add_space(3.0);
                            ui.label(
                                RichText::new(&path_str)
                                    .size(12.0)
                                    .monospace()
                                    .color(TEXT_MUTED),
                            );
                        });

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let add_btn = egui::Button::new(
                                RichText::new(ar("استخراج وإضافة"))
                                    .size(13.0)
                                    .strong()
                                    .color(Color32::from_rgb(0x0b, 0x11, 0x17)),
                            )
                            .fill(ACCENT)
                            .rounding(Rounding::same(6.0))
                            .min_size(egui::vec2(125.0, 30.0));

                            if ui.add_enabled(!state.busy, add_btn).clicked() {
                                selected_game = Some((path_str.clone(), game.name.clone()));
                            }
                        });
                    });
                });
            }
        });

    if let Some((game_dir, name)) = selected_game {
        let _ = tx.send(WorkerTask::CreateOrExtract {
            game_dir,
            name: Some(name),
            shape_rtl: state.settings.shape_rtl,
        });
        state.active_tab = AppTab::Projects;
    }
}

fn render_empty_state(ui: &mut egui::Ui, state: &AppState, tx: &Sender<WorkerTask>) {
    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.vertical_centered(|ui| {
            ui.add_space(32.0);
            ui.label(
                RichText::new(ar("لم يتم إجراء مسح للألعاب بعد"))
                    .size(17.0)
                    .strong(),
            );
            ui.add_space(8.0);
            ui.label(
                RichText::new(ar(
                    "اضغط على زر مسح الألعاب المثبتة للبحث في Steam و Epic و GOG و Xbox أو أدخل المسار يدوياً.",
                ))
                .size(13.0)
                .color(TEXT_MUTED),
            );
            ui.add_space(16.0);

            let cta_btn = egui::Button::new(
                RichText::new(if state.busy {
                    ar("جارٍ المسح...")
                } else {
                    ar("ابدأ المسح الآن")
                })
                .size(14.0)
                .strong()
                .color(Color32::from_rgb(0x0b, 0x11, 0x17)),
            )
            .fill(ACCENT)
            .rounding(Rounding::same(8.0))
            .min_size(egui::vec2(160.0, 36.0));

            if ui.add_enabled(!state.busy, cta_btn).clicked() {
                let _ = tx.send(WorkerTask::ScanGames);
            }
            ui.add_space(32.0);
        });
    });
}

fn render_launcher_badge(ui: &mut egui::Ui, launcher: &str) {
    let lower = launcher.to_lowercase();
    let (label, bg) = if lower.contains("steam") {
        ("Steam", Color32::from_rgb(27, 40, 56))
    } else if lower.contains("epic") {
        ("Epic", Color32::from_rgb(47, 47, 52))
    } else if lower.contains("gog") {
        ("GOG", Color32::from_rgb(92, 45, 145))
    } else if lower.contains("xbox") {
        ("Xbox", Color32::from_rgb(16, 124, 16))
    } else {
        (launcher, Color32::from_rgb(70, 74, 84))
    };

    render_badge(ui, label, bg, Color32::WHITE);
}

fn render_engine_badge(ui: &mut egui::Ui, engine: &str) {
    let label = if engine.trim().is_empty() {
        "generic"
    } else {
        engine
    };
    let bg = Color32::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), 38);
    render_badge(ui, label, bg, ACCENT);
}

fn render_badge(ui: &mut egui::Ui, text: &str, fill: Color32, text_color: Color32) {
    Frame::none()
        .fill(fill)
        .rounding(Rounding::same(5.0))
        .inner_margin(Margin::symmetric(8.0, 2.5))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.5).strong().color(text_color));
        });
}

fn card_frame() -> Frame {
    Frame::none()
        .fill(BG_CARD)
        .rounding(Rounding::same(10.0))
        .inner_margin(Margin::same(14.0))
        .stroke(Stroke::new(1.0, Color32::from_white_alpha(20)))
}
