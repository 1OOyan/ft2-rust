//! Z-order of the screens, in one place.
//!
//! C's mouse routing never asks "is screen X open" per widget: every
//! show/hide function flips visibility flags on the widget classes and the
//! dispatch (ft2_mouse.c:754-757) walks one global table per class, so an
//! occluded or hidden widget simply is not in the hit set. The port grew its
//! routing as per-screen boolean guards instead (swallow bands, exemption
//! rects, pushbuttons-first exceptions) and every panel round leaked one
//! class of click. This module reconstructs C's stack for the port so every
//! gate in the input code reads from here instead of re-deriving its own
//! boolean soup.
//!
//! Layer order (top to bottom), from C's show/hide calls:
//!
//! Sysreq is the modal okBox and consumes everything (ft2_mouse.c sysreq
//! gate). Top carries config / about / help / nibbles: their show*Screen
//! calls run hideTopScreen (ft2_config.c:1103, ft2_about.c:221, ft2_help.c
//! :379, ft2_nibbles.c:742). TopLeft carries transpose / adv edit / wav /
//! trim / se-ext / ie-ext, same hideTopScreen (ft2_pattern_ed.c:301/229,
//! ft2_wav_renderer.c:154, ft2_trim.c:1105). BottomPanel is disk op: it
//! runs hideTopScreen then showTopRightMainScreen (ft2_diskop.c:2284-2288),
//! so the right menu and the song box come back while the page is up.
//! BottomEditor carries the sample / instrument editors, which never hide
//! the right menu (ft2_sample_ed.c:2806, ft2_inst_ed.c:2269). Main is the
//! pattern surface, scope band, song box and pos scrollbar.
//!
//! Region visibility mirrors C's flags: hideTopScreen hides the right menu
//! and the song box (ft2_gui.c:1168-1186); the scope band dies under every
//! screen but the bare main one (ft2_sample_ed.c:3355, ft2_inst_ed.c:2686,
//! ft2_diskop.c:2286, hideTopScreen); the pattern editor hides under the
//! bottom editors (ft2_sample_ed.c:2812). The user-ordered rule of
//! 2026-12-15 ("while a panel is active no control on the layer below
//! receives mouse actions") is what the predicates below encode: C's own
//! quirks of clickable-but-hidden buttons under a panel are recorded in
//! docs/input_routing_audit.md.

/// Which screen owns the input this frame, top to bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    Sysreq,
    Top,
    TopLeft,
    BottomPanel,
    BottomEditor,
    Main,
}

/// The screen flags the stack is computed from; Ft2App fills these in so
/// stack.rs stays free of the app struct and unit-testable on its own.
#[derive(Debug, Clone, Copy, Default)]
pub struct StackFlags {
    pub sysreq: bool,
    pub config: bool,
    pub about: bool,
    pub help: bool,
    pub nibbles: bool,
    pub transpose: bool,
    pub adv_edit: bool,
    pub wav: bool,
    pub trim: bool,
    pub se_ext: bool,
    pub inst_ext: bool,
    pub disk_op: bool,
    pub samp_ed: bool,
    pub inst_ed: bool,
    pub extended: bool,
}

impl StackFlags {
    /// The stack top to bottom; empty entries omitted.
    pub fn order(&self) -> Vec<Layer> {
        let mut v = Vec::new();
        if self.sysreq {
            v.push(Layer::Sysreq);
        }
        if self.config || self.about || self.help || self.nibbles {
            v.push(Layer::Top);
        }
        if self.transpose || self.adv_edit || self.wav || self.trim || self.se_ext || self.inst_ext {
            v.push(Layer::TopLeft);
        }
        if self.disk_op {
            v.push(Layer::BottomPanel);
        }
        if self.samp_ed || self.inst_ed {
            v.push(Layer::BottomEditor);
        }
        v.push(Layer::Main);
        v
    }

    /// The topmost layer present (Sysreq included).
    pub fn top(&self) -> Layer {
        *self.order().first().unwrap_or(&Layer::Main)
    }

    /// C hides the right menu and the song box under every hideTopScreen
    /// caller (ft2_gui.c:1168-1186); disk op re-shows them
    /// (showTopRightMainScreen, ft2_gui.c:1144-1166).
    pub fn chrome_live(&self) -> bool {
        !self.config && !self.about && !self.help && !self.nibbles && !self.transpose && !self.adv_edit && !self.wav && !self.trim && !self.se_ext && !self.inst_ext
    }

    /// The scope band survives only on the bare main screen: every other
    /// screen sets ui.scopesShown = false (ft2_sample_ed.c:3355,
    /// ft2_inst_ed.c:2686, ft2_diskop.c:2286, hideTopScreen, showTopScreen).
    pub fn scope_live(&self) -> bool {
        !self.sysreq
            && !self.config
            && !self.about
            && !self.help
            && !self.nibbles
            && !self.transpose
            && !self.adv_edit
            && !self.wav
            && !self.trim
            && !self.se_ext
            && !self.inst_ext
            && !self.disk_op
            && !self.samp_ed
            && !self.inst_ed
            && !self.extended
    }

    /// The song-name textbox hides with the right menu (hideTopRightMainScreen
    /// :1186) and comes back with showTopRightMainScreen; the bottom panels
    /// and editors never hide it.
    pub fn song_box_live(&self) -> bool {
        self.chrome_live()
    }

    /// The pattern surface hides under the bottom editors
    /// (hidePatternEditor, ft2_sample_ed.c:2812 / ft2_inst_ed.c:2275) and the
    /// user-ordered rule kills it under every panel.
    pub fn pattern_live(&self) -> bool {
        !self.sysreq
            && !self.config
            && !self.about
            && !self.help
            && !self.nibbles
            && !self.transpose
            && !self.adv_edit
            && !self.wav
            && !self.trim
            && !self.se_ext
            && !self.inst_ext
            && !self.disk_op
            && !self.samp_ed
            && !self.inst_ed
    }

    /// The position scrollbar hides with the top-left screens
    /// (hideTopLeftMainScreen :1099) and the top screens.
    pub fn pos_sb_live(&self) -> bool {
        self.chrome_live()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flags() -> StackFlags {
        StackFlags::default()
    }

    #[test]
    fn stack_order_matches_c_screen_nesting() {
        let mut f = flags();
        assert_eq!(f.order(), vec![Layer::Main]);
        f.samp_ed = true;
        assert_eq!(f.order(), vec![Layer::BottomEditor, Layer::Main]);
        f.disk_op = true;
        assert_eq!(f.order(), vec![Layer::BottomPanel, Layer::BottomEditor, Layer::Main]);
        f.trim = true;
        assert_eq!(f.order(), vec![Layer::TopLeft, Layer::BottomPanel, Layer::BottomEditor, Layer::Main]);
        f.config = true;
        assert_eq!(f.order(), vec![Layer::Top, Layer::TopLeft, Layer::BottomPanel, Layer::BottomEditor, Layer::Main]);
        f.sysreq = true;
        assert_eq!(f.top(), Layer::Sysreq);
    }

    #[test]
    fn region_visibility_follows_c_flags() {
        let mut f = flags();
        assert!(f.chrome_live() && f.scope_live() && f.song_box_live() && f.pattern_live());
        f.samp_ed = true;
        assert!(f.chrome_live(), "SE never hides the right menu");
        assert!(!f.scope_live() && !f.pattern_live(), "SE hides scope and pattern");
        f.disk_op = true;
        assert!(f.chrome_live() && f.song_box_live(), "disk op re-shows right menu + song box");
        f.trim = true;
        assert!(!f.chrome_live() && !f.song_box_live(), "hideTopScreen kills both");
    }
}
