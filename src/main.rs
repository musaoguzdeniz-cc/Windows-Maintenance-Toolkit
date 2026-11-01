#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod catalog;
mod config;
mod operations;
mod system;

use catalog::{PAGES, Risk, TOOLS, ToolSpec, label, page_label, risk_label};
use config::AppSettings;
use eframe::egui::{self, Color32, RichText};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;
use system::{Event, Severity};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent};

const BG: Color32 = Color32::from_rgb(7, 7, 10);
const SIDE: Color32 = Color32::from_rgb(12, 10, 14);
const PANEL: Color32 = Color32::from_rgb(20, 16, 21);
const CRIMSON: Color32 = Color32::from_rgb(225, 18, 52);
const TEXT: Color32 = Color32::from_rgb(244, 238, 241);
const MUTED: Color32 = Color32::from_rgb(155, 139, 146);

struct Toolkit {
    settings: AppSettings,
    page: &'static str,
    snapshot: Option<Vec<(String, String)>>,
    snapshot_loading: bool,
    logs: Vec<String>,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    busy: Option<&'static str>,
    pending: Option<ToolSpec>,
    tray: Option<TrayIcon>,
    exit_requested: Arc<AtomicBool>,
    restore_requested: Arc<AtomicBool>,
}

impl Toolkit {
    fn new(context: &eframe::CreationContext<'_>) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = BG;
        visuals.window_fill = PANEL;
        visuals.override_text_color = Some(TEXT);
        context.egui_ctx.set_visuals(visuals);
        let settings = AppSettings::load();
        let (tx, rx) = mpsc::channel();
        let exit_requested = Arc::new(AtomicBool::new(false));
        let restore_requested = Arc::new(AtomicBool::new(false));
        let mut app = Self {
            settings,
            page: "dashboard",
            snapshot: None,
            snapshot_loading: true,
            logs: Vec::new(),
            tx,
            rx,
            busy: None,
            pending: None,
            tray: None,
            exit_requested: exit_requested.clone(),
            restore_requested: restore_requested.clone(),
        };
        let icon = tray_icon_image();
        let tray_ctx = context.egui_ctx.clone();
        let click_restore = restore_requested.clone();
        TrayIconEvent::set_event_handler(Some(move |event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    ..
                } | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                }
            ) {
                click_restore.store(true, Ordering::SeqCst);
                tray_ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                tray_ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                tray_ctx.request_repaint();
            }
        }));
        let menu_ctx = context.egui_ctx.clone();
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            if event.id == "show" {
                restore_requested.store(true, Ordering::SeqCst);
                menu_ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                menu_ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            } else if event.id == "quit" {
                exit_requested.store(true, Ordering::SeqCst);
                menu_ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                menu_ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            menu_ctx.request_repaint();
        }));
        let menu = Menu::with_items(&[
            &MenuItem::with_id("show", "Show", true, None),
            &MenuItem::with_id("quit", "Exit", true, None),
        ]);
        let mut builder = TrayIconBuilder::new()
            .with_icon(icon)
            .with_tooltip("Windows Maintenance Toolkit");
        if let Ok(menu) = menu {
            builder = builder.with_menu(Box::new(menu));
        }
        match builder.build() {
            Ok(tray) => {
                let _ = tray.set_visible(false);
                app.tray = Some(tray);
            }
            Err(error) => app.log(
                Severity::Warning,
                format!("Tray icon unavailable: {error}"),
                None,
            ),
        }
        app.cleanup_old_logs();
        app.log(
            Severity::Info,
            "Windows Maintenance Toolkit initialized — Barracuda Systems.",
            None,
        );
        app.refresh_snapshot();
        app
    }

    fn tr(&self) -> bool {
        self.settings.language == "tr"
    }

    fn log(&mut self, severity: Severity, message: impl AsRef<str>, code: Option<i32>) {
        let line = format!(
            "[{}] [{}] {}{}",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
            severity.name(),
            message.as_ref(),
            code.map(|v| format!(" [exit={v}]")).unwrap_or_default()
        );
        self.logs.push(line.clone());
        if self.logs.len() > 1000 {
            self.logs.drain(..500);
        }
        if let Ok(dir) = config::logs_dir() {
            if fs::create_dir_all(&dir).is_ok() {
                let name = format!("wmt-{}.log", chrono::Local::now().format("%Y-%m-%d"));
                if let Ok(mut file) = OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(dir.join(name))
                {
                    let _ = writeln!(file, "{line}");
                }
            }
        }
    }

    fn cleanup_old_logs(&self) {
        let Ok(dir) = config::logs_dir() else { return };
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let duration = Duration::from_secs(u64::from(self.settings.log_retention_days) * 86_400);
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("log") {
                continue;
            }
            let Ok(metadata) = fs::symlink_metadata(&path) else {
                continue;
            };
            if !metadata.is_file() || metadata.file_type().is_symlink() {
                continue;
            }
            let expired = metadata
                .modified()
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age > duration);
            if expired {
                let _ = fs::remove_file(path);
            }
        }
    }

    fn refresh_snapshot(&mut self) {
        self.snapshot_loading = true;
        system::start_snapshot(self.tx.clone());
    }

    fn pump(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Log(severity, message, code) => self.log(severity, message, code),
                Event::Snapshot(result) => {
                    self.snapshot_loading = false;
                    match result {
                        Ok(snapshot) => self.snapshot = Some(snapshot),
                        Err(error) => self.log(Severity::Error, error, None),
                    }
                }
                Event::Finished(id, success) => {
                    self.busy = None;
                    self.log(
                        if success {
                            Severity::Success
                        } else {
                            Severity::Warning
                        },
                        format!(
                            "{}: {}",
                            id,
                            if success {
                                "completed"
                            } else {
                                "check the recorded exit code"
                            }
                        ),
                        None,
                    );
                }
            }
        }
    }

    fn run(&mut self, tool: ToolSpec) {
        if self.busy.is_some() {
            return;
        }
        if tool.risk != Risk::Safe && self.settings.confirm_risky_operations {
            self.pending = Some(tool);
        } else {
            self.start(tool);
        }
    }

    fn start(&mut self, tool: ToolSpec) {
        self.busy = Some(tool.id);
        self.log(
            Severity::Info,
            format!("Starting: {}", tool.name(self.tr())),
            None,
        );
        operations::start_tool(tool, self.settings.auto_restore_point, self.tx.clone());
    }

    fn save_settings(&mut self) {
        if let Err(error) = self.settings.save() {
            self.log(Severity::Error, error, None);
        }
    }

    fn export_log(&mut self) {
        let default = format!("WMT-{}.log", chrono::Local::now().format("%Y%m%d-%H%M"));
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name(&default)
            .add_filter("Log", &["log", "txt"])
            .save_file()
        {
            match fs::write(&path, self.logs.join("\r\n") + "\r\n") {
                Ok(()) => self.log(
                    Severity::Success,
                    format!("Log exported: {}", path.display()),
                    None,
                ),
                Err(error) => self.log(Severity::Error, error.to_string(), None),
            }
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("sidebar")
            .exact_size(226.0)
            .frame(
                egui::Frame::new()
                    .fill(SIDE)
                    .inner_margin(egui::Margin::symmetric(14, 18)),
            )
            .show(ui, |ui| {
                ui.label(
                    RichText::new("BARRACUDA")
                        .color(CRIMSON)
                        .size(21.0)
                        .strong(),
                );
                ui.label(
                    RichText::new("WINDOWS MAINTENANCE")
                        .color(TEXT)
                        .size(12.0)
                        .strong(),
                );
                ui.label(RichText::new("TOOLKIT  /  RUST").color(MUTED).size(10.0));
                ui.add_space(22.0);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for &page in PAGES {
                        let selected = self.page == page;
                        let color = if selected { CRIMSON } else { MUTED };
                        let button = egui::Button::new(
                            RichText::new(page_label(page, self.tr())).color(if selected {
                                TEXT
                            } else {
                                color
                            }),
                        )
                        .fill(if selected {
                            Color32::from_rgb(65, 10, 25)
                        } else {
                            SIDE
                        })
                        .frame(false)
                        .min_size(egui::vec2(194.0, 32.0));
                        if ui.add(button).clicked() {
                            self.page = page;
                            if page == "dashboard" {
                                self.refresh_snapshot();
                            }
                        }
                    }
                });
            });
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(page_label(self.page, self.tr()).to_uppercase())
                        .color(TEXT)
                        .size(25.0)
                        .strong(),
                );
                ui.label(
                    RichText::new(label("subtitle", self.tr()))
                        .color(MUTED)
                        .size(12.0),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let text = if self.busy.is_some() {
                    label("running", self.tr())
                } else {
                    label("ready", self.tr())
                };
                ui.label(
                    RichText::new(format!("● {text}")).color(if self.busy.is_some() {
                        CRIMSON
                    } else {
                        Color32::from_rgb(91, 195, 133)
                    }),
                );
                if self.busy.is_some() && self.settings.animations {
                    ui.spinner();
                }
                let mut tr = self.tr();
                egui::ComboBox::from_id_salt("language")
                    .selected_text(if tr { "Türkçe" } else { "English" })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut tr, false, "English");
                        ui.selectable_value(&mut tr, true, "Türkçe");
                    });
                if tr != self.tr() {
                    self.settings.language = if tr { "tr" } else { "en" }.into();
                    self.save_settings();
                }
            });
        });
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);
    }

    fn dashboard(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button(label("refresh", self.tr())).clicked() {
                self.refresh_snapshot();
            }
            if self.snapshot_loading {
                ui.spinner();
                ui.label(label("loading", self.tr()));
            }
        });
        ui.add_space(8.0);
        if let Some(snapshot) = &self.snapshot {
            egui::Grid::new("snapshot")
                .num_columns(2)
                .spacing([13.0, 11.0])
                .striped(true)
                .show(ui, |ui| {
                    for (key, value) in snapshot {
                        ui.label(
                            RichText::new(key.to_uppercase())
                                .color(CRIMSON)
                                .size(11.0)
                                .strong(),
                        );
                        ui.label(RichText::new(value).color(TEXT).size(13.0));
                        ui.end_row();
                    }
                });
        }
    }

    fn category(&mut self, ui: &mut egui::Ui) {
        let tools: Vec<_> = TOOLS
            .iter()
            .copied()
            .filter(|tool| tool.category == self.page)
            .collect();
        for tool in tools {
            egui::Frame::new()
                .fill(PANEL)
                .corner_radius(8.0)
                .inner_margin(egui::Margin::same(14))
                .outer_margin(egui::Margin::symmetric(0, 4))
                .show(ui, |ui| {
                    ui.set_min_width(700.0);
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(tool.name(self.tr()))
                                    .size(16.0)
                                    .strong()
                                    .color(TEXT),
                            );
                            ui.label(RichText::new(tool.description(self.tr())).color(MUTED));
                            ui.label(
                                RichText::new(tool.preview)
                                    .monospace()
                                    .color(Color32::from_rgb(185, 164, 171))
                                    .size(11.0),
                            );
                            ui.label(
                                RichText::new(risk_label(tool.risk, self.tr()))
                                    .color(match tool.risk {
                                        Risk::Safe => Color32::from_rgb(91, 195, 133),
                                        _ => CRIMSON,
                                    })
                                    .size(11.0),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add_enabled(
                                    self.busy.is_none(),
                                    egui::Button::new(
                                        RichText::new(label("run", self.tr())).color(TEXT),
                                    )
                                    .fill(CRIMSON),
                                )
                                .clicked()
                            {
                                self.run(tool);
                            }
                        });
                    });
                });
        }
    }

    fn settings(&mut self, ui: &mut egui::Ui) {
        let tr = self.tr();
        egui::Frame::new()
            .fill(PANEL)
            .inner_margin(egui::Margin::same(20))
            .show(ui, |ui| {
                let mut changed = false;
                changed |= ui
                    .checkbox(
                        &mut self.settings.confirm_risky_operations,
                        if tr {
                            "Riskli işlemleri onayla"
                        } else {
                            "Confirm risky operations"
                        },
                    )
                    .changed();
                changed |= ui
                    .checkbox(
                        &mut self.settings.auto_restore_point,
                        if tr {
                            "Riskli işlemlerden önce geri yükleme noktası oluştur"
                        } else {
                            "Create restore point before risky operations"
                        },
                    )
                    .changed();
                changed |= ui
                    .checkbox(
                        &mut self.settings.minimize_to_tray,
                        if tr {
                            "Küçültünce bildirim alanına al"
                        } else {
                            "Minimize to tray"
                        },
                    )
                    .changed();
                changed |= ui
                    .checkbox(
                        &mut self.settings.animations,
                        if tr {
                            "İlerleme göstergeleri"
                        } else {
                            "Progress indicators"
                        },
                    )
                    .changed();
                ui.horizontal(|ui| {
                    ui.label(if tr {
                        "Günlük saklama (gün)"
                    } else {
                        "Log retention (days)"
                    });
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut self.settings.log_retention_days)
                                .range(1..=365),
                        )
                        .changed();
                });
                if changed {
                    self.save_settings();
                }
            });
    }

    fn history(&mut self, ui: &mut egui::Ui) {
        let Ok(dir) = config::logs_dir() else { return };
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let mut files: Vec<_> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("log"))
            .collect();
        files.sort_by(|a, b| b.cmp(a));
        for path in files.into_iter().take(50) {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if ui.button(name).clicked() {
                let _ = std::process::Command::new("notepad.exe").arg(&path).spawn();
            }
        }
    }

    fn confirmation(&mut self, ctx: &egui::Context) {
        let Some(tool) = self.pending else { return };
        let tr = self.tr();
        egui::Window::new(tool.name(tr))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(label("confirm", tr));
                ui.label(RichText::new(tool.preview).monospace().color(MUTED));
                ui.horizontal(|ui| {
                    if ui.button(label("cancel", tr)).clicked() {
                        self.pending = None;
                    }
                    if ui
                        .add(egui::Button::new(label("run", tr)).fill(CRIMSON))
                        .clicked()
                    {
                        self.pending = None;
                        self.start(tool);
                    }
                });
            });
    }
}

impl eframe::App for Toolkit {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.pump();
        if let Some(tray) = &self.tray {
            let restoring = self.restore_requested.swap(false, Ordering::SeqCst);
            let closing = ui.ctx().input(|input| input.viewport().close_requested());
            if self.settings.minimize_to_tray
                && !self.exit_requested.load(Ordering::SeqCst)
                && closing
            {
                let _ = tray.set_visible(true);
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::CancelClose);
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Visible(false));
            } else if self.settings.minimize_to_tray
                && !restoring
                && ui
                    .ctx()
                    .input(|input| input.viewport().minimized == Some(true))
            {
                let _ = tray.set_visible(true);
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Visible(false));
            } else if ui
                .ctx()
                .input(|input| input.viewport().minimized == Some(false))
            {
                let _ = tray.set_visible(false);
            }
        }
        ui.ctx().request_repaint_after(Duration::from_millis(200));
        self.sidebar(ui);
        egui::Panel::bottom("activity")
            .exact_size(210.0)
            .frame(
                egui::Frame::new()
                    .fill(PANEL)
                    .inner_margin(egui::Margin::symmetric(16, 9)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(label("activity", self.tr()))
                            .color(CRIMSON)
                            .strong(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(label("export", self.tr())).clicked() {
                            self.export_log();
                        }
                        if ui.button(label("clear", self.tr())).clicked() {
                            self.logs.clear();
                        }
                    });
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        for line in &self.logs {
                            ui.label(RichText::new(line).monospace().size(11.0).color(MUTED));
                        }
                    });
            });
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(BG)
                    .inner_margin(egui::Margin::same(20)),
            )
            .show(ui, |ui| {
                self.header(ui);
                egui::ScrollArea::vertical().show(ui, |ui| match self.page {
                    "dashboard" => self.dashboard(ui),
                    "settings" => self.settings(ui),
                    "logs" => self.history(ui),
                    "about" => {
                        ui.heading("WINDOWS MAINTENANCE TOOLKIT");
                        ui.label("Barracuda Systems · Version 3.0.0 · Rust · Windows x64");
                        ui.hyperlink(
                            "https://github.com/musaoguzdeniz-cc/Windows-Maintenance-Toolkit",
                        );
                        ui.label(label("no_percent", self.tr()));
                    }
                    _ => self.category(ui),
                });
            });
        self.confirmation(ui.ctx());
    }
}

fn tray_icon_image() -> Icon {
    let mut rgba = Vec::with_capacity(16 * 16 * 4);
    for y in 0..16 {
        for x in 0..16 {
            let edge = x == 0 || x == 15 || y == 0 || y == 15;
            rgba.extend_from_slice(if edge {
                &[8, 8, 12, 255]
            } else {
                &[225, 18, 52, 255]
            });
        }
    }
    Icon::from_rgba(rgba, 16, 16).expect("static tray icon is valid")
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1420.0, 900.0])
            .with_min_inner_size([1160.0, 760.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Windows Maintenance Toolkit — Barracuda Systems",
        options,
        Box::new(|context| Ok(Box::new(Toolkit::new(context)))),
    )
}
