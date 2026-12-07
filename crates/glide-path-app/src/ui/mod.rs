//! Front ends.

#[cfg(any(feature = "bevy", test))]
mod art;
#[cfg(any(feature = "bevy", test))]
mod asset_paths;
#[cfg(feature = "bevy")]
mod bevy_ui;
pub(crate) mod cli;
#[cfg(any(feature = "bevy", test))]
mod layout;
#[cfg(any(feature = "bevy", test))]
mod motion;
#[cfg(any(feature = "bevy", test))]
mod scene;
#[cfg(any(feature = "bevy", test))]
mod skin;

/// Open or create a skin in the isolated editor; it never starts a game or loads saves.
pub(crate) fn run_skin_editor(path: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(feature = "bevy")]
    {
        bevy_ui::editor::run(path)
    }
    #[cfg(not(feature = "bevy"))]
    {
        let _ = path;
        Err("the skin editor requires a binary built with the `bevy` feature".into())
    }
}

/// Run the Bevy front end.
#[cfg(feature = "bevy")]
pub(crate) fn run_bevy(
    assets_dir: Option<&std::path::Path>,
    catalogue: glide_path_rules::Catalogue,
) -> Result<(), Box<dyn std::error::Error>> {
    bevy_ui::run(assets_dir, catalogue)
}

/// Fallback when the binary was built without the `bevy` feature.
#[cfg(not(feature = "bevy"))]
pub(crate) fn run_bevy(
    _assets_dir: Option<&std::path::Path>,
    _catalogue: glide_path_rules::Catalogue,
) -> Result<(), Box<dyn std::error::Error>> {
    Err("this binary was built without the `bevy` feature".into())
}
