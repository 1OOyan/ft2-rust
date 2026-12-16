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
//! and the song box (ft2_gui.c:1168-1186); the scope band dies under the
//! top screens, the top-left screens, the EXT editors (ft2_sample_ed.c:3355
//! and ft2_inst_ed.c:2686 are the Ext functions), disk op and the extended
//! view, while the plain SE/IE keep it; the pattern editor hides under the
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
    /// C inputBox / the sfx prompts: a blocking modal loop that pumps only
    /// the dialog (ft2_sysreqs.c), so while it is up every other surface is
    /// dead. The okBox itself is dispatched earlier in ui() and needs no
    /// zone; this flag contributes the keyboard-only input box to the tree.
    pub sfx_modal: bool,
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
    /// C re-shows the right-side chrome under every top-left resident:
    /// showTopScreen (ft2_gui.c:1228-1252) ends with showTopRightMainScreen
    /// for transpose / adv edit / wav / trim / se-ext / ie-ext, so the right
    /// menu, the instrument switcher and the song box stay visible and
    /// clickable there. The full pages (about/config/help/nibbles) and the
    /// extended editor keep them hidden: hideTopScreen without a re-show
    /// (ft2_pattern_ed.c:623, ft2_gui.c:1232-1245).
    pub fn chrome_live(&self) -> bool {
        !self.config && !self.about && !self.help && !self.nibbles && !self.extended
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
}

/// The interactive surface a zone belongs to; leaves are independent
/// panels, the way a windowing system splits the screen into owned
/// rectangular zones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// the modal okBox/inputBox layer: consumes the whole screen (C's
    /// blocking ft2_sysreqs.c loops)
    Sysreq,
    Config,
    About,
    Help,
    Nibbles,
    Transpose,
    AdvEdit,
    Wav,
    Trim,
    SeExt,
    IeExt,
    DiskOp,
    SampEd,
    InstEd,
    ChromeLeft,
    ChromeRight,
    SongBox,
    TopBand,
    Scope,
    Pattern,
    Main,
}

/// A rectangular zone owned by one screen; z high = closer to the eye.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Zone {
    pub owner: Owner,
    pub rect: [i32; 4],
    pub z: i32,
}

impl Zone {
    pub fn contains(&self, lx: usize, ly: usize) -> bool {
        lx >= self.rect[0] as usize && lx < (self.rect[0] + self.rect[2]) as usize && ly >= self.rect[1] as usize && ly < (self.rect[1] + self.rect[3]) as usize
    }
}

/// The zone tree for this frame, top first. Geometry mirrors C's screens:
/// the top screens cover the whole strip, the top-left panels the scope
/// band, disk op its own page (over the chrome column it covers), the
/// editors the pattern area, the chrome column and song box their rects,
/// and the main surface everything left. A press reaches the first zone
/// that contains it, which is exactly the windowing-system rule: the leaf
/// on top owns its rectangle.
pub fn build_zones(f: &StackFlags) -> Vec<Zone> {
    let mut v: Vec<Zone> = Vec::new();
    let mut push = |owner: Owner, rect: [i32; 4], z: i32| {
        v.push(Zone { owner, rect, z });
    };
    if f.sfx_modal {
        push(Owner::Sysreq, [0, 0, 632, 400], 200);
    }
    if f.config {
        push(Owner::Config, [0, 0, 632, 173], 100);
    }
    if f.about {
        push(Owner::About, [0, 0, 632, 173], 100);
    }
    if f.help {
        push(Owner::Help, [0, 0, 632, 173], 100);
    }
    if f.nibbles {
        push(Owner::Nibbles, [0, 0, 632, 400], 100);
    }
    if f.transpose {
        push(Owner::Transpose, [0, 92, 291, 81], 90);
    }
    if f.adv_edit {
        push(Owner::AdvEdit, [0, 92, 291, 81], 90);
    }
    if f.wav {
        push(Owner::Wav, [0, 92, 291, 81], 90);
    }
    if f.trim {
        push(Owner::Trim, [0, 92, 291, 81], 90);
    }
    if f.se_ext {
        push(Owner::SeExt, [0, 92, 291, 81], 90);
    }
    if f.inst_ext {
        push(Owner::IeExt, [0, 92, 291, 81], 90);
    }
    if f.disk_op {
        push(Owner::DiskOp, [0, 0, 356, 173], 80);
    }
    if f.samp_ed {
        push(Owner::SampEd, [0, 174, 632, 226], 70);
    }
    if f.inst_ed {
        push(Owner::InstEd, [0, 174, 632, 226], 70);
    }
    if f.chrome_live() {
        push(Owner::SongBox, [421, 155, 166, 18], 60);
        push(Owner::ChromeRight, [356, 0, 65, 173], 50);
    }
    // col2 stays drawn under every screen (C never hides it), so its leaf
    // is unconditional; the pos/song-box arrow band and the logo too
    push(Owner::ChromeLeft, [291, 0, 65, 173], 50);
    push(Owner::TopBand, [0, 0, 291, 92], 45);
    push(Owner::Main, [112, 0, 154, 32], 48);
    if f.scope_live() {
        push(Owner::Scope, [0, 92, 291, 81], 20);
    }
    if f.pattern_live() {
        push(Owner::Pattern, [0, 174, 632, 226], 10);
    }
    push(Owner::Main, [0, 0, 632, 400], 0);
    v.sort_by_key(|z| std::cmp::Reverse(z.z));
    v
}

/// The leaf that owns a point, top first; None when only the desktop
/// fallback applies.
pub fn zone_at(zones: &[Zone], lx: usize, ly: usize) -> Option<Owner> {
    zones.iter().find(|z| z.contains(lx, ly)).map(|z| z.owner)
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
        assert!(f.scope_live(), "the plain SE keeps the band (only Ext hides it, ft2_sample_ed.c:3355)");
        assert!(!f.pattern_live(), "SE hides the pattern grid");
        f.se_ext = true;
        assert!(!f.scope_live(), "the Ext editors hide the band");
        f.se_ext = false;
        f.disk_op = true;
        assert!(f.chrome_live() && f.song_box_live(), "disk op re-shows right menu + song box");
        f.trim = true;
        assert!(f.chrome_live() && f.song_box_live(), "showTopScreen re-shows both under residents (ft2_gui.c:1250)");
        f.trim = false;
        f.extended = true;
        assert!(!f.chrome_live() && !f.song_box_live(), "the extended editor hides both (ft2_pattern_ed.c:623)");
    }

    #[test]
    fn zone_tree_puts_the_top_leaf_first() {
        let mut f = flags();
        let z = build_zones(&f);
        assert_eq!(zone_at(&z, 400, 40), Some(Owner::ChromeRight));
        assert_eq!(zone_at(&z, 100, 100), Some(Owner::Scope));
        assert_eq!(zone_at(&z, 100, 300), Some(Owner::Pattern));
        f.config = true;
        let z = build_zones(&f);
        assert_eq!(zone_at(&z, 400, 40), Some(Owner::Config), "the page owns its rectangle");
        assert_eq!(zone_at(&z, 100, 300), Some(Owner::Main), "the pattern below the page is dead");
        f.config = false;
        f.disk_op = true;
        let z = build_zones(&f);
        assert_eq!(zone_at(&z, 320, 100), Some(Owner::DiskOp), "disk op covers the chrome column it overlaps");
        assert_eq!(zone_at(&z, 400, 40), Some(Owner::ChromeRight), "right menu survives disk op");
        f.disk_op = false;
        f.samp_ed = true;
        let z = build_zones(&f);
        assert_eq!(zone_at(&z, 100, 300), Some(Owner::SampEd));
        assert_eq!(zone_at(&z, 400, 40), Some(Owner::ChromeRight), "SE keeps the chrome");
        f.inst_ext = true;
        let z = build_zones(&f);
        assert_eq!(zone_at(&z, 100, 100), Some(Owner::IeExt));
        assert_eq!(
            zone_at(&z, 400, 40),
            Some(Owner::ChromeRight),
            "C showTopScreen re-shows the right menu under residents (ft2_gui.c:1250)"
        );
        f.inst_ext = false;
        f.extended = true;
        let z = build_zones(&f);
        assert_eq!(
            zone_at(&z, 400, 40),
            Some(Owner::Main),
            "the extended editor hides the right menu (ft2_pattern_ed.c:623)"
        );
        f.extended = false;
        let z = build_zones(&f);
        assert_eq!(zone_at(&z, 320, 40), Some(Owner::ChromeLeft), "col2 survives on the main screen");
        assert_eq!(zone_at(&z, 60, 20), Some(Owner::TopBand), "the pos arrows band owns its rect");
        assert_eq!(zone_at(&z, 150, 15), Some(Owner::Main), "the logo sits above the band");
        f.config = true;
        let z = build_zones(&f);
        assert_eq!(zone_at(&z, 320, 40), Some(Owner::Config), "the page leaf wins col2");
        f.config = false;
        f.inst_ext = true;
        let z = build_zones(&f);
        assert_eq!(zone_at(&z, 320, 40), Some(Owner::ChromeLeft), "top-left panels leave col2 alive as C");
    }
}
