//! Windows resource embedding: the release binaries carry the ft2-clone icon
//! (C ships the same artwork from src/gfxdata/icon in its own build).
//! winres only affects PE builds; the Linux/mac legs ignore it.

fn main() {
    // winres is referenced on every host so the dependency stays "used" off
    // Windows too; the resource step itself is PE-only
    #[cfg(not(windows))]
    let _winres_present = winres::WindowsResource::new();
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/icon/ft2-clone.ico");
        if let Err(e) = res.compile() {
            panic!("winres failed to embed the Windows icon: {e}");
        }
    }
}
