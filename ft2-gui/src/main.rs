//! ft2-gui: egui GUI for the ft2-core FastTracker II engine.
//!
//! XM player with a read-only pattern view: open a module, play/stop,
//! watch the position, click rows/orders to seek. The engine lives on the
//! audio thread (see [`ft2_core::playback`]); the GUI talks to it through
//! the player's command channel and polls its playback position per frame.

use eframe::egui;
use ft2_core::data::{Module, PatternNote};
use ft2_core::loader::load_module_auto;
use ft2_core::playback::Player;
use ft2_core::tables::note_to_name;

/// XM effect number (0..=35) -> tracker letter (0-9, A-Z).
fn efx_letter(efx: u8) -> char {
    if efx < 10 {
        (b'0' + efx) as char
    } else {
        (b'A' + efx - 10) as char
    }
}

/// One pattern cell as tracker-style text: `C-4 01 D 0A`, `---`, etc.
fn cell_text(n: &PatternNote) -> String {
    let mut s = String::new();
    if n.note > 0 {
        if let Some((name, octave)) = note_to_name(n.note) {
            s.push_str(name);
            s.push_str(&octave.to_string());
        } else {
            s.push_str("---");
        }
        s.push(' ');
        if n.instr > 0 {
            s.push_str(&format!("{:02X}", n.instr));
        } else {
            s.push_str("..");
        }
    } else {
        s.push_str("---");
    }
    if n.efx > 0 {
        s.push(' ');
        s.push(efx_letter(n.efx));
        s.push_str(&format!("{:02X}", n.efx_data));
    }
    s
}

struct Ft2App {
    player: Option<Player>,
    module: Option<Module>,
    path: String,
    status: String,
    playing: bool,
    position: Option<(u16, u8, u8)>,
}

impl Ft2App {
    fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        Self {
            player: None,
            module: None,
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
                self.module = None;
                return;
            }
        };

        match load_module_auto(&bytes) {
            Ok(m) => {
                self.module = Some(m);
                let name = String::from_utf8_lossy(&self.module.as_ref().unwrap().song.name)
                    .trim_matches('\0')
                    .trim()
                    .to_string();
                self.status = format!("loaded {name}");
            }
            Err(e) => {
                self.status = format!("{path}: {e}");
                self.module = None;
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

    fn seek(&mut self, song_pos: i16, row: i16) {
        if let Some(p) = self.player.as_ref() {
            p.seek(song_pos, row);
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

    fn module_name(m: &Module) -> String {
        String::from_utf8_lossy(&m.song.name)
            .trim_matches('\0')
            .trim()
            .to_string()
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
                    .add_enabled(self.module.is_some() && !self.playing, egui::Button::new("Play"))
                    .clicked()
                {
                    self.play();
                }
                if ui.add_enabled(self.playing, egui::Button::new("Stop")).clicked() {
                    self.stop();
                }
                ui.separator();
                ui.colored_label(
                    if self.playing {
                        egui::Color32::LIGHT_GREEN
                    } else {
                        egui::Color32::GRAY
                    },
                    &self.status,
                );
            });
        });

        egui::CentralPanel::default().show(ui, |ui| {
            let Some(module) = self.module.as_ref() else {
                ui.centered_and_justified(|ui| {
                    ui.label("No module loaded. Enter a path above and press Open.");
                });
                return;
            };

            let name = Self::module_name(module);
            ui.horizontal(|ui| {
                ui.heading(&name);
                ui.separator();
                ui.monospace(format!(
                    "{} ch  {} BPM  speed {}",
                    module.song.num_channels, module.song.bpm, module.song.speed
                ));
            });
            ui.separator();

            // Order list: click to seek to that order.
            let song_len = module.song.song_length as usize;
            let orders: Vec<u8> = module.song.orders[..song_len].to_vec();
            let mut pending_seek: Option<(i16, i16)> = None;
            ui.horizontal_wrapped(|ui| {
                ui.label("Orders:");
                for (i, o) in orders.iter().enumerate() {
                    let current = self.position.map_or(false, |(sp, _, _)| sp as usize == i);
                    let resp = ui.selectable_label(current, format!("{i}:{o}"));
                    if resp.clicked() {
                        pending_seek = Some((i as i16, 0));
                    }
                }
            });
            ui.separator();

            // Pattern view of the pattern currently being played.
            let (song_pos, patt, row) = match self.position {
                Some(p) => p,
                None => {
                    ui.label("Press Play to start.");
                    return;
                }
            };
            let patt_idx = patt as usize;
            let Some(Some(pattern)) = module.patterns.get(patt_idx) else {
                ui.label(format!("pattern {patt_idx} is empty"));
                return;
            };
            let num_ch = module.song.num_channels.min(ft2_core::consts::MAX_CHANNELS);
            ui.monospace(format!(
                "pattern {patt_idx}  ({}/{})",
                pattern.num_rows,
                num_ch
            ));

            egui::ScrollArea::vertical().show(ui, |ui| {
                egui::Grid::new("pattern")
                    .num_columns(num_ch + 1)
                    .show(ui, |ui| {
                        for r in 0..pattern.num_rows {
                            let is_cur = r as u8 == row;
                            let row_label = format!("{r:02X}");
                            let row_resp = ui.selectable_label(is_cur, row_label);
                            if row_resp.clicked() {
                                pending_seek = Some((song_pos as i16, r as i16));
                            }
                            for ch in 0..num_ch {
                                let n = pattern.get(r, ch);
                                let txt = cell_text(&n);
                                if is_cur {
                                    ui.colored_label(egui::Color32::LIGHT_GREEN, txt);
                                } else {
                                    ui.monospace(txt);
                                }
                            }
                            ui.end_row();
                        }
                    });
            });
            if let Some((sp, r)) = pending_seek {
                self.seek(sp, r);
            }
        });
    }
}

fn main() -> eframe::Result<()> {
    // Optional: `ft2-gui song.xm` auto-loads the module on startup.
    let initial = std::env::args()
        .skip(1)
        .next()
        .filter(|p| std::path::Path::new(p).is_file());

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([900.0, 600.0]),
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