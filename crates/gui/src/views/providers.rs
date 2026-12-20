use std::sync::mpsc::Sender;

use arabizer_providers::protect_secret;
use eframe::egui::{
    self, Color32, ComboBox, Frame, Grid, RichText, Rounding, ScrollArea, Slider, Stroke, TextEdit,
    Vec2,
};

use crate::state::{AppSettings, AppState, WorkerTask};
use crate::theme::{ar, ACCENT, BG_CARD, DANGER, SUCCESS, TEXT_MUTED};

const PROVIDERS: &[(&str, &str, &str, &str)] = &[
    ("ollama", "Ollama (محلي)", "http://localhost:11434", "qwen2.5:14b"),
    (
        "gemini",
        "Google Gemini",
        "https://generativelanguage.googleapis.com/v1beta",
        "gemini-2.5-flash",
    ),
    ("openai", "OpenAI / Compatible", "https://api.openai.com/v1", "gpt-4o-mini"),
    (
        "azure",
        "Azure OpenAI",
        "https://<resource>.openai.azure.com",
        "gpt-4o",
    ),
];

const STYLE_PROFILES: &[(&str, &str)] = &[
    ("fusha", "فصحى (Fusha)"),
    ("natural", "طبيعي (Natural)"),
    ("dramatic", "درامي (Dramatic)"),
    ("humorous", "فكاهي (Humorous)"),
];

pub fn render(ui: &mut egui::Ui, state: &mut AppState, tx: &Sender<WorkerTask>) {
    ScrollArea::vertical()
        .id_salt("providers_view_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_max_width(780.0);

            ui.heading(RichText::new(ar("إعدادات المزودين والترجمة")).size(20.0).strong());
            ui.label(
                RichText::new(ar("اختر مزود الذكاء الاصطناعي واضبط النموذج وتشفير المفاتيح عبر Windows DPAPI."))
                    .color(TEXT_MUTED)
                    .size(12.5),
            );
            ui.add_space(12.0);

            // Provider selection
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(ar("مزود الذكاء الاصطناعي")).strong());
                ui.add_space(6.0);

                ui.horizontal_wrapped(|ui| {
                    for &(id, label, default_url, default_model) in PROVIDERS {
                        let selected = state.settings.provider == id;
                        if ui.radio(selected, ar(label)).clicked() && !selected {
                            state.settings.provider = id.to_string();
                            if state.settings.base_url.trim().is_empty()
                                || PROVIDERS.iter().any(|&(_, _, u, _)| u == state.settings.base_url)
                            {
                                state.settings.base_url = default_url.to_string();
                            }
                            if state.settings.model.trim().is_empty()
                                || PROVIDERS.iter().any(|&(_, _, _, m)| m == state.settings.model)
                            {
                                state.settings.model = default_model.to_string();
                            }
                            state.api_key_input.clear();
                        }
                    }
                });
            });

            ui.add_space(10.0);

            let active_provider = state.settings.provider.clone();
            let url_hint = PROVIDERS
                .iter()
                .find(|&&(id, _, _, _)| id == active_provider.as_str())
                .map(|&(_, _, u, _)| u)
                .unwrap_or("https://api.openai.com/v1");

            // Model & endpoint
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(ar("النموذج والاتصال")).strong());
                ui.add_space(8.0);

                Grid::new("provider_endpoint_grid")
                    .num_columns(2)
                    .spacing([14.0, 10.0])
                    .show(ui, |ui| {
                        ui.label(ar("اسم النموذج (Model)"));
                        ui.add(
                            TextEdit::singleline(&mut state.settings.model)
                                .hint_text(match active_provider.as_str() {
                                    "ollama" => "qwen2.5:14b",
                                    "gemini" => "gemini-2.5-flash",
                                    "azure" => "deployment-name",
                                    _ => "gpt-4o-mini",
                                })
                                .desired_width(340.0),
                        );
                        ui.end_row();

                        ui.label(ar("رابط الخدمة (Base URL)"));
                        ui.horizontal(|ui| {
                            ui.add(
                                TextEdit::singleline(&mut state.settings.base_url)
                                    .hint_text(url_hint)
                                    .desired_width(340.0),
                            );
                            if ui.button(ar("افتراضي")).clicked() {
                                state.settings.base_url = url_hint.to_string();
                            }
                        });
                        ui.end_row();

                        if active_provider == "azure" {
                            ui.label("Azure API Version");
                            ui.add(
                                TextEdit::singleline(&mut state.settings.api_version)
                                    .hint_text("2024-10-21")
                                    .desired_width(220.0),
                            );
                            ui.end_row();
                        }
                    });
            });

            ui.add_space(10.0);

            // Translation profile
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(ar("إعدادات الترجمة")).strong());
                ui.add_space(8.0);

                Grid::new("provider_translation_grid")
                    .num_columns(2)
                    .spacing([14.0, 10.0])
                    .show(ui, |ui| {
                        ui.label(ar("حد الدفعة"));
                        ui.add(
                            Slider::new(&mut state.settings.batch_limit, 1..=500)
                                .suffix(" lines"),
                        );
                        ui.end_row();

                        ui.label(ar("أسلوب الترجمة"));
                        let current_label = STYLE_PROFILES
                            .iter()
                            .find(|&&(id, _)| id == state.settings.style_profile.as_str())
                            .map(|&(_, label)| label)
                            .unwrap_or("فصحى (Fusha)");

                        ComboBox::from_id_salt("style_profile_selector")
                            .selected_text(ar(current_label))
                            .width(220.0)
                            .show_ui(ui, |ui| {
                                for &(id, label) in STYLE_PROFILES {
                                    ui.selectable_value(
                                        &mut state.settings.style_profile,
                                        id.to_string(),
                                        ar(label),
                                    );
                                }
                            });
                        ui.end_row();
                    });
            });

            ui.add_space(10.0);

            // API key encryption (DPAPI)
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(ar("مفتاح API (تشفير Windows DPAPI)")).strong());
                ui.add_space(6.0);

                if active_provider == "ollama" {
                    ui.label(
                        RichText::new(ar("Ollama يعمل محلياً ولا يحتاج إلى مفتاح API."))
                            .color(TEXT_MUTED),
                    );
                } else {
                    let is_saved = !encrypted_key_slot(&mut state.settings, &active_provider)
                        .trim()
                        .is_empty();
                    let (badge, color) = if is_saved {
                        (ar("محفوظ ومشفّر عبر DPAPI"), SUCCESS)
                    } else {
                        (ar("غير مضبوط بعد"), TEXT_MUTED)
                    };
                    ui.label(RichText::new(badge).color(color).small());
                    ui.add_space(6.0);

                    ui.horizontal(|ui| {
                        ui.add(
                            TextEdit::singleline(&mut state.api_key_input)
                                .password(true)
                                .hint_text("API key...")
                                .desired_width(300.0),
                        );

                        let can_encrypt = !state.api_key_input.trim().is_empty();
                        if ui
                            .add_enabled(can_encrypt, egui::Button::new(ar("تشفير وحفظ المفتاح")))
                            .clicked()
                        {
                            match protect_secret(state.api_key_input.trim()) {
                                Ok(encrypted) => {
                                    *encrypted_key_slot(&mut state.settings, &active_provider) =
                                        encrypted;
                                    state.api_key_input.clear();
                                    state.last_error = None;
                                    state.last_notice = Some("تم تشفير المفتاح، اضغط حفظ الإعدادات لتثبيته.".to_string());
                                }
                                Err(err) => {
                                    state.last_error = Some(format!(
                                        "DPAPI encryption error: {err}"
                                    ));
                                }
                            }
                        }

                        if is_saved && ui.button(ar("مسح المفتاح")).clicked() {
                            encrypted_key_slot(&mut state.settings, &active_provider).clear();
                            state.last_notice = Some("تم مسح المفتاح من الذاكرة.".to_string());
                        }
                    });
                }
            });

            ui.add_space(14.0);

            ui.horizontal(|ui| {
                let save_btn = egui::Button::new(
                    RichText::new(ar("حفظ الإعدادات"))
                        .color(Color32::from_rgb(0x0b, 0x11, 0x17))
                        .strong(),
                )
                .fill(ACCENT)
                .rounding(Rounding::same(6.0))
                .min_size(Vec2::new(170.0, 34.0));

                if ui.add(save_btn).clicked() {
                    let pending_key = state.api_key_input.trim().to_string();
                    if active_provider != "ollama" && !pending_key.is_empty() {
                        match protect_secret(&pending_key) {
                            Ok(encrypted) => {
                                *encrypted_key_slot(&mut state.settings, &active_provider) = encrypted;
                                state.api_key_input.clear();
                            }
                            Err(err) => {
                                state.last_error = Some(format!("DPAPI encryption error: {err}"));
                            }
                        }
                    }
                    match state.settings.save() {
                        Ok(()) => {
                            let _ = tx.send(WorkerTask::UpdateSettings(state.settings.clone()));
                            state.last_error = None;
                            state.last_notice = Some("تم حفظ إعدادات المزود بنجاح.".to_string());
                        }
                        Err(err) => {
                            state.last_error = Some(format!("Failed to save settings: {err}"));
                        }
                    }
                }

                if let Some(err) = state.last_error.as_deref() {
                    ui.label(RichText::new(err).color(DANGER).small());
                }
            });
        });
}

fn card_frame() -> Frame {
    Frame::none()
        .fill(BG_CARD)
        .rounding(Rounding::same(8.0))
        .stroke(Stroke::new(1.0, Color32::from_white_alpha(18)))
        .inner_margin(16.0)
}

fn encrypted_key_slot<'a>(settings: &'a mut AppSettings, provider: &str) -> &'a mut String {
    match provider {
        "gemini" => &mut settings.encrypted_gemini_key,
        "azure" => &mut settings.encrypted_azure_key,
        _ => &mut settings.encrypted_openai_key,
    }
}
