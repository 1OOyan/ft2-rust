//! Windows resource embedding: the release binaries carry the ft2-clone icon
//! (C ships the same artwork from src/gfxdata/icon in its own build).
//! winres only affects PE builds; the Linux/mac legs ignore it.

fn main() {
    // C's about line embeds __DATE__ (ft2_about.c:255); mirror that with the
    // compile date in the same "Mon DD YYYY" layout (blank-padded day)
    let date = std::process::Command::new("date")
        .args(["+%b %e %Y"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim_end().to_string())
        .unwrap_or_else(|| "Jan  1 2026".to_string());
    println!("cargo:rustc-env=BUILD_DATE={date}");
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
