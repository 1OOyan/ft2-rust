//! ft2-gui: egui GUI for the ft2-core FastTracker II engine.
//!
//! Minimal XM player: open a module, play/stop, watch the position.
//! The engine lives on the audio thread (see [`ft2_core::playback`]);
//! the GUI talks to it through the player's command channel and polls
//! its playback position once per frame.

use eframe::egui;
use ft2_core::loader::load_xm;
use ft2_core::playback::Player;

/// Static module info extracted on the main thread when a file is opened
/// (the audio thread keeps its own copy of the loaded module).
struct ModuleInfo {
    name: String,
    num_channels: usize,
    num_instruments: usize,
    num_patterns: usize,
    bpm: u16,
    speed: u16,
    song_length: u16,
    orders: Vec<u8>,
}

fn module_info_from_xm(bytes: &[u8]) -> Option<ModuleInfo> {
    let m = load_xm(bytes).ok()?;
    let name = String::from_utf8_lossy(&m.song.name)
        .trim_matches('\0')
        .trim()
        .to_string();
    let num_instruments = m.instruments.iter().filter(|i| i.is_some()).count();
    let num_patterns = m.patterns.iter().filter(|p| p.is_some()).count();
    let orders: Vec<u8> = m
        .song
        .orders
        .iter()
        .copied()
        .take(m.song.song_length as usize)
        .collect();
    Some(ModuleInfo {
        name,
        num_channels: m.song.num_channels,
        num_instruments,
        num_patterns,
        bpm: m.song.bpm,
        speed: m.song.speed,
        song_length: m.song.song_length,
        orders,
    })
}

struct Ft2App {
    player: Option<Player>,
    info: Option<ModuleInfo>,
    path: String,
    status: String,
    playing: bool,
    position: Option<(u16, u8, u8)>,
}

impl Ft2App {
    fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        Self {
            player: None,
            info: None,
            path: String::new(),
            status: "Open an XM file to start.".to_string(),
            playing: false,
            position: None,
        }
    }

    fn open_file(&mut self, path: &str) {
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                self.status = format!("failed to read {path}: {e}");
                self.info = None;
                return;
            }
        };

        // Main-thread copy for display info (the audio thread loads its own).
        match module_info_from_xm(&bytes) {
            Some(info) => self.info = Some(info),
            None => {
                self.status = format!("{path}: not a valid XM module");
                self.info = None;
                return;
            }
        }

        // (Re)create the player if needed.
        if self.player.is_none() {
            match Player::new() {
                Ok(p) => self.player = Some(p),
                Err(e) => {
                    self.status = format!("audio playback unavailable: {e}");
                    return;
                }
            }
        }

        self.playing = false;
        self.position = None;
        if let Some(p) = self.player.as_ref() {
            p.load(bytes);
        }
        let name = self.info.as_ref().map(|i| i.name.clone()).unwrap_or_default();
        self.status = format!("loaded {name}");
    }

    fn play(&mut self) {
        if let Some(p) = self.player.as_ref() {
            p.play();
            self.playing = true;
            self.status = "playing".to_string();
        }
    }

    fn stop(&mut self) {
        if let Some(p) = self.player.as_ref() {
            p.stop();
            self.playing = false;
            self.status = "stopped".to_string();
        }
    }

    fn poll_player(&mut self) {
        if let Some(p) = self.player.as_ref() {
            if !p.is_running() && self.playing {
                self.playing = false;
                self.status = "audio stream stopped".to_string();
            }
            self.position = p.position();
        }
    }
}

impl eframe::App for Ft2App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_player();
        if self.playing {
            // Keep repainting so the position readout stays live.
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        }

        egui::Panel::top("top").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("XM file:");
                ui.text_edit_singleline(&mut self.path);
                if ui.button("Open").clicked() && !self.path.trim().is_empty() {
                    let path = self.path.trim().to_string();
                    self.open_file(&path);
                }
                ui.separator();
                if ui
                    .add_enabled(self.info.is_some() && !self.playing, egui::Button::new("Play"))
                    .clicked()
                {
                    self.play();
                }
                if ui
                    .add_enabled(self.playing, egui::Button::new("Stop"))
                    .clicked()
                {
                    self.stop();
                }
            });
        });

        egui::CentralPanel::default().show(ui, |ui| {
            if let Some(info) = self.info.as_ref() {
                ui.heading(&info.name);
                ui.separator();

                egui::Grid::new("info").striped(true).show(ui, |ui| {
                    ui.label("Channels:");
                    ui.label(info.num_channels.to_string());
                    ui.end_row();
                    ui.label("Instruments:");
                    ui.label(info.num_instruments.to_string());
                    ui.end_row();
                    ui.label("Patterns:");
                    ui.label(info.num_patterns.to_string());
                    ui.end_row();
                    ui.label("Song length:");
                    ui.label(format!("{} orders", info.song_length));
                    ui.end_row();
                    ui.label("BPM:");
                    ui.label(info.bpm.to_string());
                    ui.end_row();
                    ui.label("Speed:");
                    ui.label(info.speed.to_string());
                    ui.end_row();
                });

                ui.add_space(8.0);
                ui.separator();

                match self.position {
                    Some((song_pos, patt, row)) => {
                        ui.monospace(format!(
                            "position: order {song_pos}  pattern {patt}  row {row}"
                        ));
                    }
                    None => {
                        ui.label(self.playing.then(|| "playing...").unwrap_or("idle"));
                    }
                }

                ui.add_space(8.0);
                ui.colored_label(
                    if self.playing {
                        egui::Color32::LIGHT_GREEN
                    } else {
                        egui::Color32::GRAY
                    },
                    &self.status,
                );

                // Order list (clickable would be a later milestone).
                if !info.orders.is_empty() {
                    ui.add_space(8.0);
                    ui.separator();
                    ui.label("Orders:");
                    ui.horizontal_wrapped(|ui| {
                        for (i, o) in info.orders.iter().enumerate() {
                            ui.label(format!("{i}:{o}"));
                        }
                    });
                }
            } else {
                ui.centered_and_justified(|ui| {
                    ui.label("No module loaded. Enter a path above and press Open.");
                });
            }
        });
    }
}

fn main() -> eframe::Result<()> {
    // Optional: `ft2-gui song.xm` auto-loads the module on startup.
    let initial = std::env::args().skip(1).next().filter(|p| {
        let ok = std::path::Path::new(p).is_file();
        if !ok {
            eprintln!("ft2-gui: no such file: {p}");
        }
        ok
    });

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([720.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native(
        "ft2-gui — FastTracker II clone (Rust)",
        options,
        Box::new(move |cc| {
            let mut app = Ft2App::new(cc);
            if let Some(path) = initial.as_deref() {
                app.path = path.to_string();
                app.open_file(path);
            }
            Ok(Box::new(app))
        }),
    )
}