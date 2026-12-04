//! Glide Path: fly with a partner at this computer or over the network, or with a computer
//! pilot. Everything is configured from in-game menus; the only argument picks the front end.

mod flight;
mod menu;
mod saves;
mod setup;
mod ui;

use std::process::ExitCode;

use clap::{Parser, ValueEnum};

/// Command-line options.
#[derive(Debug, Parser)]
#[command(version, about = "Glide Path, a co-op landing game for two pilots")]
struct Args {
    /// Front end to use (the window, when built with the `bevy` feature).
    #[arg(long, value_enum, default_value_t = UiKind::DEFAULT)]
    ui: UiKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum UiKind {
    /// Text interface in the terminal.
    Cli,
    /// Graphical interface (requires the `bevy` feature).
    Bevy,
}

impl UiKind {
    /// The window when it is built in, else the terminal.
    const DEFAULT: Self = if cfg!(feature = "bevy") {
        Self::Bevy
    } else {
        Self::Cli
    };
}

fn main() -> ExitCode {
    let result = match Args::parse().ui {
        UiKind::Cli => ui::cli::run(),
        UiKind::Bevy => ui::run_bevy(),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}
