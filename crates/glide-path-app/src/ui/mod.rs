//! Front ends.

#[cfg(feature = "bevy")]
mod bevy_ui;
pub(crate) mod cli;

/// Run the Bevy front end.
#[cfg(feature = "bevy")]
pub(crate) fn run_bevy() -> Result<(), Box<dyn std::error::Error>> {
    bevy_ui::run()
}

/// Fallback when the binary was built without the `bevy` feature.
#[cfg(not(feature = "bevy"))]
pub(crate) fn run_bevy() -> Result<(), Box<dyn std::error::Error>> {
    Err("this binary was built without the `bevy` feature".into())
}
