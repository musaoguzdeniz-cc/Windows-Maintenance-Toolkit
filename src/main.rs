#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod theme;

const THEME_APP: &str = "Windows Maintenance Toolkit";

mod catalog;
mod config;
mod operations;
mod system;

use catalog::{PAGES, Risk, TOOLS, ToolSpec, label, page_label, risk_label};
use config::AppSettings;
use eframe::egui::{self, RichText};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;
use system::{Event, Severity};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent};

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
    cleanup_preview: Option<Vec<operations::CleanupGroup>>,
    preview_loading: bool,
    repair_steps: [(String, String); 4],
    repair_exit: Option<i32>,
    tray: Option<TrayIcon>,
    exit_requested: Arc<AtomicBool>,
    restore_requested: Arc<AtomicBool>,
}

impl Toolkit {
    fn new(context: &eframe::CreationContext<'_>) -> Self {
        theme::load(&context.egui_ctx, THEME_APP);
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
            cleanup_preview: None,
            preview_loading: false,
            repair_steps: Default::default(),
            repair_exit: None,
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
                Event::CleanupPreview(groups) => {
                    self.busy = None;
                    self.preview_loading = false;
                    self.cleanup_preview = Some(groups);
                }
                Event::RepairStep(index, state, detail) => {
                    if let Some(step) = self.repair_steps.get_mut(index) {
                        *step = (state, detail);
                    }
                }
                Event::RepairExit(code) => self.repair_exit = Some(code),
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
        if self.busy.is_some() || self.pending.is_some() {
            return;
        }
        if tool.id == "temp_cleanup" {
            self.pending = Some(tool);
            self.busy = Some(tool.id);
            self.preview_loading = true;
            operations::preview_cleanup(self.tx.clone());
        } else if tool.risk != Risk::Safe && self.settings.confirm_risky_operations {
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
        if tool.id == "update_repair" {
            self.repair_steps = Default::default();
            self.repair_exit = None;
        }
        operations::start_tool(
            tool,
            self.settings.auto_restore_point,
            self.cleanup_preview.take().unwrap_or_default(),
            self.tx.clone(),
        );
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
        let colors = theme::colors(ui.ctx());
        egui::Panel::left("sidebar")
            .exact_size(226.0)
            .frame(
                egui::Frame::new()
                    .fill(colors.surface)
                    .inner_margin(egui::Margin::symmetric(14, 18)),
            )
            .show(ui, |ui| {
                ui.label(
                    RichText::new("BARRACUDA")
                        .color(colors.accent_text)
                        .size(21.0)
                        .strong(),
                );
                ui.label(
                    RichText::new("WINDOWS MAINTENANCE")
                        .color(colors.text)
                        .size(12.0)
                        .strong(),
                );
                ui.label(
                    RichText::new("TOOLKIT  /  RUST")
                        .color(colors.muted)
                        .size(10.0),
                );
                ui.add_space(22.0);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for &page in PAGES {
                        let selected = self.page == page;
                        let color = if selected {
                            colors.accent_text
                        } else {
                            colors.muted
                        };
                        let button = egui::Button::new(
                            RichText::new(page_label(page, self.tr())).color(if selected {
                                colors.text
                            } else {
                                color
                            }),
                        )
                        .fill(if selected {
                            colors.selected
                        } else {
                            colors.surface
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
        let colors = theme::colors(ui.ctx());
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(page_label(self.page, self.tr()).to_uppercase())
                        .color(colors.text)
                        .size(25.0)
                        .strong(),
                );
                ui.label(
                    RichText::new(label("subtitle", self.tr()))
                        .color(colors.muted)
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
                        colors.accent_text
                    } else {
                        colors.success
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
        let colors = theme::colors(ui.ctx());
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
                                .color(colors.secondary_text)
                                .size(11.0)
                                .strong(),
                        );
                        ui.label(RichText::new(value).color(colors.text).size(13.0));
                        ui.end_row();
                    }
                });
        }
    }

    fn category(&mut self, ui: &mut egui::Ui) {
        let colors = theme::colors(ui.ctx());
        let tools: Vec<_> = TOOLS
            .iter()
            .copied()
            .filter(|tool| tool.category == self.page)
            .collect();
        for tool in tools {
            egui::Frame::new()
                .fill(colors.surface)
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
                                    .color(colors.text),
                            );
                            ui.label(
                                RichText::new(tool.description(self.tr())).color(colors.muted),
                            );
                            ui.label(
                                RichText::new(tool.preview)
                                    .monospace()
                                    .color(colors.muted)
                                    .size(11.0),
                            );
                            ui.label(
                                RichText::new(risk_label(tool.risk, self.tr()))
                                    .color(match tool.risk {
                                        Risk::Safe => colors.success,
                                        Risk::Caution => colors.warning,
                                        _ => colors.error,
                                    })
                                    .size(11.0),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add_enabled(
                                    self.busy.is_none(),
                                    egui::Button::new(
                                        RichText::new(label("run", self.tr()))
                                            .color(colors.on_accent),
                                    )
                                    .fill(colors.accent),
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
        let colors = theme::colors(ui.ctx());
        let tr = self.tr();
        egui::Frame::new()
            .fill(colors.surface)
            .inner_margin(egui::Margin::same(20))
            .show(ui, |ui| {
                ui.heading(if tr { "Görünüm" } else { "Appearance" });
                theme::picker(ui, THEME_APP, if tr { "Tema" } else { "Theme" });
                ui.separator();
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
        let colors = theme::colors(ctx);
        let Some(tool) = self.pending else { return };
        let tr = self.tr();
        egui::Window::new(tool.name(tr))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                let mut can_run = true;
                if tool.id == "temp_cleanup" {
                    can_run = false;
                    if self.preview_loading {
                        ui.spinner();
                        ui.label(if tr {
                            "Klasörler taranıyor…"
                        } else {
                            "Scanning folders…"
                        });
                    }
                    if let Some(groups) = &mut self.cleanup_preview {
                        ui.label(if tr {
                            "Temizlenecek klasörleri seç. Alan tahminidir."
                        } else {
                            "Choose folders to clean. Space is estimated."
                        });
                        for group in groups {
                            let title = format!(
                                "{} · {} {} · {:.1} MiB",
                                group.root.display(),
                                group.count(),
                                if tr { "dosya" } else { "files" },
                                group.bytes as f64 / 1_048_576.0
                            );
                            ui.add_enabled(
                                group.count() > 0,
                                egui::Checkbox::new(&mut group.selected, title),
                            );
                            if group.skipped > 0 {
                                ui.weak(format!(
                                    "{} · {}",
                                    if tr {
                                        "Taramada atlanan öğe"
                                    } else {
                                        "Skipped while scanning"
                                    },
                                    group.skipped
                                ));
                            }
                            can_run |= group.selected && group.count() > 0;
                        }
                    }
                } else {
                    ui.label(label("confirm", tr));
                    ui.label(RichText::new(tool.preview).monospace().color(colors.muted));
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !self.preview_loading,
                            egui::Button::new(label("cancel", tr)),
                        )
                        .clicked()
                    {
                        self.pending = None;
                        self.cleanup_preview = None;
                    }
                    if ui
                        .add_enabled(
                            can_run,
                            egui::Button::new(
                                RichText::new(label("run", tr)).color(colors.on_accent),
                            )
                            .fill(colors.accent),
                        )
                        .clicked()
                    {
                        self.pending = None;
                        self.start(tool);
                    }
                });
            });
    }

    fn repair_progress(&self, ui: &mut egui::Ui) {
        if self.repair_steps.iter().all(|(state, _)| state.is_empty())
            && self.busy != Some("update_repair")
            && self.repair_exit.is_none()
        {
            return;
        }
        let tr = self.tr();
        let names = if tr {
            [
                "Güncelleme hizmetlerini durdur",
                "İndirme önbelleğini temizle",
                "Hizmetleri geri yükle",
                "Yeniden başlatma durumunu kontrol et",
            ]
        } else {
            [
                "Stop update services",
                "Clear the download cache",
                "Restore services",
                "Check restart status",
            ]
        };
        ui.group(|ui| {
            ui.strong(if tr {
                "Windows Update onarımı"
            } else {
                "Windows Update repair"
            });
            for (index, (state, detail)) in self.repair_steps.iter().enumerate() {
                let status = match (state.as_str(), tr) {
                    ("running", true) => "Sürüyor",
                    ("running", false) => "Running",
                    ("done", true) => "Tamamlandı",
                    ("done", false) => "Completed",
                    ("failed", true) => "Başarısız",
                    ("failed", false) => "Failed",
                    ("skipped", true) => "Atlandı",
                    ("skipped", false) => "Skipped",
                    ("restart", true) => "Yeniden başlatma bekleniyor",
                    ("restart", false) => "Restart pending",
                    (_, true) => "Bekliyor",
                    (_, false) => "Waiting",
                };
                ui.label(format!("{}. {} · {status}", index + 1, names[index]));
                if !detail.is_empty() {
                    ui.colored_label(theme::colors(ui.ctx()).error, detail);
                }
            }
            if let Some(code) = self.repair_exit {
                ui.weak(format!(
                    "{} {code}",
                    if tr { "Çıkış kodu" } else { "Exit code" }
                ));
            }
        });
    }
}

impl eframe::App for Toolkit {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let colors = theme::colors(ui.ctx());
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
                    .fill(colors.surface)
                    .inner_margin(egui::Margin::symmetric(16, 9)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(label("activity", self.tr()))
                            .color(colors.accent_text)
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
                            ui.label(
                                RichText::new(line)
                                    .monospace()
                                    .size(11.0)
                                    .color(colors.muted),
                            );
                        }
                    });
            });
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(colors.background)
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
                    "windows_update" => {
                        self.repair_progress(ui);
                        self.category(ui);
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
