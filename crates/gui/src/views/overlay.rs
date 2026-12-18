use std::path::PathBuf;
use std::sync::mpsc::Sender;

use arabizer_overlay::{CaptureRegion, Hotkey};
use eframe::egui::{self, Color32, ComboBox, DragValue, Frame, Grid, Margin, RichText, Rounding, ScrollArea, Slider, Stroke, TextEdit};

use crate::state::{AppState, WorkerTask};
use crate::theme::{ar, ACCENT, BG_CARD, SUCCESS, TEXT_MUTED};

const AVAILABLE_HOTKEYS: [Hotkey; 5] = [
    Hotkey::F8,
    Hotkey::F9,
    Hotkey::F10,
    Hotkey::F11,
    Hotkey::F12,
];

fn hotkey_label(hotkey: &Hotkey) -> &'static str {
    match hotkey {
        Hotkey::F8 => "F8",
        Hotkey::F9 => "F9",
        Hotkey::F10 => "F10",
        Hotkey::F11 => "F11",
        Hotkey::F12 => "F12",
        Hotkey::Custom(_) => "Custom",
    }
}

fn render_hotkey_selector(ui: &mut egui::Ui, id_salt: &str, current: &mut Hotkey) {
    ComboBox::from_id_salt(id_salt)
        .selected_text(hotkey_label(current))
        .width(120.0)
        .show_ui(ui, |ui| {
            for option in AVAILABLE_HOTKEYS {
                ui.selectable_value(current, option, hotkey_label(&option));
            }
        });
}

pub fn render(ui: &mut egui::Ui, state: &mut AppState, tx: &Sender<WorkerTask>) {
    let border_color = ui.visuals().widgets.noninteractive.bg_stroke.color;
    let save_feedback_id = egui::Id::new("overlay_config_saved_at");
    let now = ui.input(|i| i.time);

    ScrollArea::vertical()
        .id_salt("overlay_view_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(4.0);
            ui.heading(RichText::new(ar("إعدادات التراكب الفوري (Overlay)")).size(20.0).strong());
            ui.label(
                RichText::new(ar(
                    "إعداد مسارات نماذج OCR والترجمة المحلية والاختصارات لتراكب الشاشة.",
                ))
                .size(13.0)
                .color(TEXT_MUTED),
            );
            ui.add_space(12.0);

            Frame::none()
                .fill(BG_CARD)
                .rounding(Rounding::same(8.0))
                .inner_margin(Margin::symmetric(14.0, 10.0))
                .stroke(Stroke::new(1.0, ACCENT.linear_multiply(0.45)))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(ar(
                            "ملاحظة: محرك الالتقاط الحي قيد التطوير للإصدار القادم، وتُحفظ هذه الإعدادات الآن وتُحمّل تلقائياً.",
                        ))
                        .color(TEXT_MUTED),
                    );
                });

            ui.add_space(12.0);

            Frame::none()
                .fill(BG_CARD)
                .rounding(Rounding::same(10.0))
                .inner_margin(Margin::same(16.0))
                .stroke(Stroke::new(1.0, border_color))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(ar("إعدادات التراكب")).size(16.0).strong());
                    ui.add_space(10.0);

                    let ocr_path = state.overlay_ocr_path.trim().to_owned();
                    let mt_path = state.overlay_mt_path.trim().to_owned();
                    let cfg = &mut state.settings.overlay;

                    Grid::new("overlay_config_grid")
                        .num_columns(2)
                        .spacing([16.0, 12.0])
                        .show(ui, |ui| {
                            ui.label("OCR Model (PaddleOCR ONNX)");
                            ui.add(
                                TextEdit::singleline(&mut state.overlay_ocr_path)
                                    .desired_width(f32::INFINITY)
                                    .hint_text("models/paddleocr.onnx"),
                            );
                            ui.end_row();

                            ui.label("MT Model (Bergamot / MarianMT)");
                            ui.add(
                                TextEdit::singleline(&mut state.overlay_mt_path)
                                    .desired_width(f32::INFINITY)
                                    .hint_text("models/bergamot-en-ar"),
                            );
                            ui.end_row();

                            ui.label(ar("الشفافية (Opacity)"));
                            ui.add(
                                Slider::new(&mut cfg.opacity, 0.1..=1.0)
                                    .step_by(0.05)
                                    .fixed_decimals(2),
                            );
                            ui.end_row();

                            ui.label(ar("الحد الأدنى للثقة"));
                            ui.add(
                                Slider::new(&mut cfg.min_confidence, 0.1..=1.0)
                                    .step_by(0.05)
                                    .fixed_decimals(2),
                            );
                            ui.end_row();

                            ui.label(ar("سعة الذاكرة المؤقتة"));
                            ui.add(
                                DragValue::new(&mut cfg.cache_capacity)
                                    .speed(10.0)
                                    .range(1..=100_000)
                                    .suffix(" entries"),
                            );
                            ui.end_row();

                            ui.label(ar("اختصار إظهار التراكب"));
                            render_hotkey_selector(
                                ui,
                                "overlay_toggle_hotkey_combo",
                                &mut cfg.hotkeys.toggle_overlay,
                            );
                            ui.end_row();

                            ui.label(ar("اختصار بدء/إيقاف الالتقاط"));
                            render_hotkey_selector(
                                ui,
                                "overlay_capture_hotkey_combo",
                                &mut cfg.hotkeys.toggle_capture,
                            );
                            ui.end_row();
                        });

                    ui.add_space(14.0);
                    ui.separator();
                    ui.add_space(10.0);

                    let mut region_enabled = cfg.capture_region.is_some();
                    if ui
                        .checkbox(&mut region_enabled, ar("تحديد منطقة التقاط مخصصة"))
                        .changed()
                    {
                        if region_enabled {
                            cfg.capture_region = Some(CaptureRegion {
                                x: 0,
                                y: 0,
                                width: 1280,
                                height: 720,
                            });
                        } else {
                            cfg.capture_region = None;
                        }
                    }

                    if let Some(region) = cfg.capture_region.as_mut() {
                        ui.add_space(8.0);
                        ui.indent("capture_region_fields", |ui| {
                            Grid::new("capture_region_grid")
                                .num_columns(4)
                                .spacing([12.0, 8.0])
                                .show(ui, |ui| {
                                    ui.label("X");
                                    ui.add(DragValue::new(&mut region.x).speed(1.0).suffix(" px"));
                                    ui.label("Y");
                                    ui.add(DragValue::new(&mut region.y).speed(1.0).suffix(" px"));
                                    ui.end_row();

                                    ui.label("Width");
                                    ui.add(
                                        DragValue::new(&mut region.width)
                                            .speed(1.0)
                                            .range(1..=16_384)
                                            .suffix(" px"),
                                    );
                                    ui.label("Height");
                                    ui.add(
                                        DragValue::new(&mut region.height)
                                            .speed(1.0)
                                            .range(1..=16_384)
                                            .suffix(" px"),
                                    );
                                    ui.end_row();
                                });
                        });
                    }

                    ui.add_space(16.0);

                    ui.horizontal(|ui| {
                        let save_btn = egui::Button::new(
                            RichText::new(ar("حفظ إعدادات التراكب"))
                                .color(Color32::from_rgb(0x0b, 0x11, 0x17))
                                .strong(),
                        )
                        .fill(ACCENT)
                        .rounding(Rounding::same(6.0))
                        .min_size(egui::vec2(170.0, 32.0));

                        if ui.add(save_btn).clicked() {
                            cfg.ocr_model_path = PathBuf::from(ocr_path.as_str());
                            cfg.mt_model_path = PathBuf::from(mt_path.as_str());
                            match state.settings.save() {
                                Ok(()) => {
                                    let _ = tx.send(WorkerTask::UpdateSettings(state.settings.clone()));
                                    ui.data_mut(|d| d.insert_temp(save_feedback_id, now));
                                    state.last_notice = Some(ar("تم حفظ إعدادات التراكب."));
                                }
                                Err(err) => {
                                    state.last_error = Some(format!("Failed to save overlay config: {err}"));
                                }
                            }
                        }

                        if let Some(saved_at) = ui.data(|d| d.get_temp::<f64>(save_feedback_id)) {
                            if now - saved_at < 2.5 {
                                ui.label(RichText::new(ar("تم الحفظ")).color(SUCCESS).strong());
                            }
                        }
                    });
                });
        });
}
