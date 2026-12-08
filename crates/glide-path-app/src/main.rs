//! Glide Path: fly with a partner at this computer or over the network, or with a computer
//! pilot. The command line selects the front end and external data locations.

mod flight;
mod menu;
mod saves;
mod setup;
mod ui;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, ValueEnum};

/// Version of the external skin contract, independent of the application version.
pub(crate) const SKIN_VERSION: u32 = 10;

/// Command-line options.
#[derive(Debug, Parser)]
#[command(version, about = "Glide Path, a co-op landing game for two pilots")]
struct Args {
    /// Front end to use (the window, when built with the `bevy` feature).
    #[arg(long, value_enum, default_value_t = UiKind::DEFAULT)]
    ui: UiKind,
    /// Root directory containing skin directories (defaults to `assets` next to the executable).
    #[arg(long)]
    assets_dir: Option<PathBuf>,
    /// Root directory containing the catalogue (defaults to `data` next to the executable).
    #[arg(long)]
    data_dir: Option<PathBuf>,
    /// Print the supported skin compatibility version and exit.
    #[arg(long)]
    skin_version: bool,
    /// Edit a skin metadata file, creating it beside existing artwork if missing.
    #[arg(long, value_name = "SKIN_RON", conflicts_with_all = ["ui", "data_dir", "assets_dir", "skin_version"])]
    skin_editor: Option<PathBuf>,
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
    let args = Args::parse();
    if args.skin_version {
        println!("{SKIN_VERSION}");
        return ExitCode::SUCCESS;
    }

    if let Some(path) = args.skin_editor {
        return match ui::run_skin_editor(&path) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("error: {error}");
                ExitCode::FAILURE
            }
        };
    }
    let data_dir = match args.data_dir {
        Some(path) => path,
        None => match std::env::current_exe() {
            Ok(path) => {
                if let Some(parent) = path.parent() {
                    parent.join("data")
                } else {
                    eprintln!("error: executable has no parent directory");
                    return ExitCode::FAILURE;
                }
            }
            Err(error) => {
                eprintln!("error: cannot locate executable: {error}");
                return ExitCode::FAILURE;
            }
        },
    };
    let catalogue = match glide_path_rules::Catalogue::load(&data_dir) {
        Ok(catalogue) => catalogue,
        Err(error) => {
            eprintln!("error loading catalogue: {error}");
            return ExitCode::FAILURE;
        }
    };
    for overridden in catalogue.overrides() {
        eprintln!("custom data overrides {overridden}");
    }
    let result = match args.ui {
        UiKind::Cli => ui::cli::run(catalogue),
        UiKind::Bevy => ui::run_bevy(args.assets_dir.as_deref(), catalogue),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_mode_has_its_own_path_and_excludes_game_configuration() {
        let args = Args::try_parse_from(["glide-path", "--skin-editor", "skin.ron"]);
        assert!(args.is_ok_and(|args| args.skin_editor == Some(PathBuf::from("skin.ron"))));
        for flag in ["--ui", "--data-dir", "--assets-dir"] {
            let value = if flag == "--ui" { "cli" } else { "directory" };
            assert!(
                Args::try_parse_from(["glide-path", "--skin-editor", "skin.ron", flag, value])
                    .is_err()
            );
        }
        assert!(Args::try_parse_from(["glide-path", "--new-skin-editor", "skin.ron"]).is_err());
    }
}
