#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod state;
mod theme;
mod views;
mod worker;

use std::sync::mpsc::{self, Receiver, Sender};

use eframe::egui::{self, Color32, Frame, Margin, RichText, Rounding, Stroke, Vec2};
use state::{AppSettings, AppState, AppTab, WorkerEvent, WorkerTask};
use theme::{ar, ACCENT, ACCENT_DIM, BG_DARK, BG_SIDEBAR, DANGER, SUCCESS, TEXT_MUTED, TEXT_PRIMARY};

struct ArabizerApp {
    state: AppState,
    task_tx: Sender<WorkerTask>,
    event_rx: Receiver<WorkerEvent>,
}

impl ArabizerApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply_theme(&cc.egui_ctx);
        theme::load_arabic_fonts(&cc.egui_ctx);

        let settings = AppSettings::load_or_default();
        let (task_tx, task_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();

        let _handle = worker::spawn_worker(settings.clone(), task_rx, event_tx);
        let _ = task_tx.send(WorkerTask::LoadProjects);

        Self {
            state: AppState::new(settings),
            task_tx,
            event_rx,
        }
    }

    fn drain_events(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.event_rx.try_recv() {
            self.state.apply_event(ev);
        }
        if self.state.busy {
            ctx.request_repaint();
        }
    }
}

impl eframe::App for ArabizerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_events(ctx);

        // Left navigation sidebar
        egui::SidePanel::left("sidebar")
            .resizable(false)
            .exact_width(196.0)
            .frame(
                Frame::none()
                    .fill(BG_SIDEBAR)
                    .inner_margin(Margin::symmetric(12.0, 16.0))
                    .stroke(Stroke::new(1.0, Color32::from_white_alpha(14))),
            )
            .show(ctx, |ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("ArabizerRS")
                            .size(20.0)
                            .strong()
                            .color(ACCENT),
                    );
                    ui.label(
                        RichText::new(ar("تعريب الألعاب v2.2"))
                            .size(12.0)
                            .color(TEXT_MUTED),
                    );

                    ui.add_space(16.0);
                    ui.separator();
                    ui.add_space(10.0);

                    for tab in AppTab::ALL {
                        let selected = self.state.active_tab == tab;
                        let fill = if selected {
                            ACCENT_DIM
                        } else {
                            Color32::TRANSPARENT
                        };
                        let stroke = if selected {
                            Stroke::new(1.0, ACCENT)
                        } else {
                            Stroke::NONE
                        };
                        let text_color = if selected {
                            Color32::WHITE
                        } else {
                            TEXT_PRIMARY
                        };

                        let btn = egui::Button::new(
                            RichText::new(ar(tab.label_ar()))
                                .size(14.5)
                                .strong()
                                .color(text_color),
                        )
                        .fill(fill)
                        .stroke(stroke)
                        .rounding(Rounding::same(8.0))
                        .min_size(Vec2::new(ui.available_width(), 36.0));

                        if ui.add(btn).clicked() {
                            self.state.active_tab = tab;
                            if tab == AppTab::Editor {
                                if let Some(pid) = self.state.selected_project_id {
                                    if self.state.editor_entries.is_empty() && !self.state.busy {
                                        let _ = self.task_tx.send(WorkerTask::SearchEntries {
                                            project_id: pid,
                                            query: self.state.editor_query.clone(),
                                            status: self.state.editor_status.clone(),
                                            offset: 0,
                                            limit: self.state.editor_limit,
                                        });
                                    }
                                }
                            }
                        }
                        ui.add_space(4.0);
                    }

                    ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                        if let Some(pid) = self.state.selected_project_id {
                            if let Some(p) = self.state.projects.iter().find(|p| p.id == pid) {
                                Frame::none()
                                    .fill(Color32::from_white_alpha(8))
                                    .rounding(Rounding::same(8.0))
                                    .inner_margin(Margin::same(10.0))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.label(
                                            RichText::new(ar("المشروع النشط"))
                                                .small()
                                                .color(TEXT_MUTED),
                                        );
                                        ui.label(
                                            RichText::new(&p.name)
                                                .strong()
                                                .color(ACCENT),
                                        );
                                        ui.label(
                                            RichText::new(p.engine_id.as_str())
                                                .small()
                                                .color(TEXT_MUTED),
                                        );
                                    });
                            }
                        }
                    });
                });
            });

        // Bottom status bar
        egui::TopBottomPanel::bottom("status_bar")
            .exact_height(30.0)
            .frame(
                Frame::none()
                    .fill(BG_SIDEBAR)
                    .inner_margin(Margin::symmetric(14.0, 5.0))
                    .stroke(Stroke::new(1.0, Color32::from_white_alpha(14))),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if self.state.busy {
                        ui.spinner();
                        ui.label(
                            RichText::new(ar(&self.state.busy_label))
                                .small()
                                .color(ACCENT),
                        );
                    } else if let Some(err) = self.state.last_error.as_deref() {
                        ui.label(RichText::new(err).small().color(DANGER));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("X").clicked() {
                                self.state.last_error = None;
                            }
                        });
                    } else if let Some(msg) = self.state.last_notice.as_deref() {
                        ui.label(RichText::new(ar(msg)).small().color(SUCCESS));
                    } else {
                        ui.label(RichText::new(ar("جاهز")).small().color(TEXT_MUTED));
                    }
                });
            });

        // Main content area
        egui::CentralPanel::default()
            .frame(
                Frame::none()
                    .fill(BG_DARK)
                    .inner_margin(Margin::same(18.0)),
            )
            .show(ctx, |ui| match self.state.active_tab {
                AppTab::Home => views::home::render(ui, &mut self.state, &self.task_tx),
                AppTab::Projects => views::projects::render(ui, &mut self.state, &self.task_tx),
                AppTab::Editor => views::editor::render(ui, &mut self.state, &self.task_tx),
                AppTab::Glossary => views::glossary::render(ui, &mut self.state, &self.task_tx),
                AppTab::Providers => views::providers::render(ui, &mut self.state, &self.task_tx),
                AppTab::Overlay => views::overlay::render(ui, &mut self.state, &self.task_tx),
                AppTab::Settings => views::settings::render(ui, &mut self.state, &self.task_tx),
            });
    }
}

fn main() -> eframe::Result<()> {
    let icon_rgba = include_bytes!("../assets/icon_32.rgba").to_vec();
    let icon = std::sync::Arc::new(egui::IconData {
        rgba: icon_rgba,
        width: 32,
        height: 32,
    });

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("ArabizerRS v2.2")
            .with_icon(icon)
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([880.0, 580.0]),
        ..Default::default()
    };

    eframe::run_native(
        "ArabizerRS",
        options,
        Box::new(|cc| Ok(Box::new(ArabizerApp::new(cc)))),
    )
}
