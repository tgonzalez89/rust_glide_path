//! Discover skins and remember the local player's selection.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use bevy::prelude::{Assets, Image, Resource};
use serde::{Deserialize, Serialize};
use tabletop_menu::Menu;

use super::draw::SkinArt;
use crate::menu::GpMenu;
use crate::ui::skin::Skin;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Preferences {
    skin: Option<String>,
}

#[derive(Resource, Debug)]
pub(super) struct Skins {
    root: Option<PathBuf>,
    preferences: Result<PathBuf, String>,
    names: Vec<String>,
    selected: Option<String>,
}

impl Skins {
    pub(super) fn start(root: Option<PathBuf>) -> (Self, Vec<String>) {
        #[cfg(not(test))]
        let preferences = directories::ProjectDirs::from("", "", glide_path_rules::GAME_ID)
            .map(|dirs| dirs.config_dir().join("preferences.ron"))
            .ok_or_else(|| "cannot locate the local preferences directory".to_owned());
        #[cfg(test)]
        let preferences = Ok(std::env::temp_dir().join("glide-path-test-preferences.ron"));
        Self::at(root, preferences)
    }

    fn at(root: Option<PathBuf>, preferences: Result<PathBuf, String>) -> (Self, Vec<String>) {
        let mut diagnostics = Vec::new();
        let names = root
            .as_deref()
            .map_or_else(Vec::new, |root| discover(root, &mut diagnostics));
        let saved =
            preferences.as_ref().map_err(Clone::clone).and_then(
                |path| match std::fs::read_to_string(path) {
                    Ok(text) => ron::from_str::<Preferences>(&text)
                        .map(Some)
                        .map_err(|error| format!("cannot parse {}: {error}", path.display())),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                    Err(error) => Err(format!("cannot read {}: {error}", path.display())),
                },
            );
        let default = names
            .iter()
            .find(|name| name.as_str() == "default")
            .cloned();
        let selected = match saved {
            Ok(Some(Preferences { skin: Some(name) })) if names.contains(&name) => Some(name),
            Ok(Some(Preferences { skin: Some(name) })) => {
                diagnostics.push(format!(
                    "saved skin '{name}' is unavailable; using {}",
                    fallback_name(default.as_deref())
                ));
                default
            }
            Ok(Some(Preferences { skin: None })) => None,
            Ok(None) => default,
            Err(error) => {
                diagnostics.push(format!(
                    "{error}; using {}",
                    fallback_name(default.as_deref())
                ));
                default
            }
        };
        (
            Self {
                root,
                preferences,
                names,
                selected,
            },
            diagnostics,
        )
    }

    pub(super) fn names(&self) -> &[String] {
        &self.names
    }

    pub(super) fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    pub(super) fn select(&mut self, selected: Option<String>) -> Result<(), String> {
        if selected
            .as_ref()
            .is_some_and(|name| !self.names.contains(name))
        {
            return Err("the selected skin is no longer available".to_owned());
        }
        let path = self.preferences.as_ref().map_err(Clone::clone)?;
        let parent = path
            .parent()
            .ok_or("preferences file has no parent directory")?;
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
        let text = ron::to_string(&Preferences {
            skin: selected.clone(),
        })
        .map_err(|error| format!("cannot serialize preferences: {error}"))?;
        Self::write_preferences(path, text.as_bytes())?;
        self.selected = selected;
        Ok(())
    }

    fn write_preferences(path: &Path, text: &[u8]) -> Result<(), String> {
        static WRITES: AtomicU64 = AtomicU64::new(0);
        let unique = WRITES.fetch_add(1, Ordering::Relaxed);
        let temporary = path.with_extension(format!("{}.{}.tmp", std::process::id(), unique));
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|error| format!("cannot create {}: {error}", temporary.display()))?;
        let result = file.write_all(text).and_then(|()| file.sync_all());
        drop(file);
        let result = result.and_then(|()| std::fs::rename(&temporary, path));
        if let Err(error) = result {
            let cleanup = std::fs::remove_file(&temporary);
            return match cleanup {
                Ok(()) => Err(format!("cannot write {}: {error}", path.display())),
                Err(cleanup) => Err(format!(
                    "cannot write {}: {error}; cannot remove {}: {cleanup}",
                    path.display(),
                    temporary.display()
                )),
            };
        }
        Ok(())
    }

    pub(super) fn load_art(&self, images: &mut Assets<Image>) -> (SkinArt, Vec<String>) {
        let mut diagnostics = Vec::new();
        let mut layers = Vec::new();
        let Some(root) = self.root.as_deref() else {
            return (
                SkinArt::from_layers(Path::new(""), layers, images).0,
                diagnostics,
            );
        };
        let Some(selected) = self.selected() else {
            return (SkinArt::from_layers(root, layers, images).0, diagnostics);
        };
        for name in std::iter::once("default").chain((selected != "default").then_some(selected)) {
            match Skin::read(root, name) {
                Ok(Some((skin, errors))) => {
                    diagnostics.extend(errors);
                    layers.push((name, skin));
                }
                Ok(None) if name == selected => {
                    diagnostics.push(format!("skin '{name}' is unavailable"));
                }
                Ok(None) => {}
                Err(error) => diagnostics.push(error),
            }
        }
        let (art, errors) = SkinArt::from_layers(root, layers, images);
        diagnostics.extend(errors);
        (art, diagnostics)
    }
}

fn fallback_name(selected: Option<&str>) -> &str {
    selected.unwrap_or("code-drawn graphics")
}

pub(super) fn report(menu: &mut Menu<GpMenu>, diagnostics: &[String]) {
    if diagnostics.is_empty() {
        return;
    }
    for diagnostic in diagnostics {
        bevy::log::warn!("{diagnostic}");
    }
    let mut message = diagnostics.iter().take(3).cloned().collect::<Vec<_>>();
    if diagnostics.len() > 3 {
        message.push(format!(
            "{} more issues; see the log.",
            diagnostics.len() - 3
        ));
    }
    menu.set_message(Some(message.join("\n")));
}

fn discover(root: &Path, diagnostics: &mut Vec<String>) -> Vec<String> {
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(error) => {
            diagnostics.push(format!("cannot read {}: {error}", root.display()));
            return Vec::new();
        }
    };
    let mut names = Vec::new();
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                diagnostics.push(format!("cannot list {}: {error}", root.display()));
                continue;
            }
        };
        let name = match entry.file_name().into_string() {
            Ok(name) => name,
            Err(name) => {
                diagnostics.push(format!(
                    "skin directory name is not Unicode: {}",
                    Path::new(&name).display()
                ));
                continue;
            }
        };
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => match Skin::read(root, &name) {
                Ok(Some(_)) => names.push(name),
                Ok(None) => {}
                Err(error) => diagnostics.push(error),
            },
            Ok(_) => {}
            Err(error) => diagnostics.push(format!(
                "cannot inspect {}: {error}",
                entry.path().display()
            )),
        }
    }
    names.sort();
    names
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::clipboard::Clipboard;
    use bevy::prelude::{App, AppExit, Update};
    use bevy::ui_widgets::Activate;
    use glide_path_rules::Seat;
    use tabletop_core::Engine;

    use crate::menu::{GpMenu, Screen};
    use crate::ui::art::{ArtKey, Board};
    use crate::ui::asset_paths::{IdKind, id_filename};
    use crate::ui::bevy_ui::state::{Shared, State, UiAction};
    use crate::ui::bevy_ui::systems::{on_activate, sync_skin_selection};
    use crate::ui::layout::Layout;

    const PNG: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6,
        0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 248, 255, 255, 255,
        127, 0, 9, 251, 3, 253, 42, 134, 227, 138, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    const PNG_2X: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 2, 8, 6,
        0, 0, 0, 114, 182, 13, 36, 0, 0, 0, 14, 73, 68, 65, 84, 120, 156, 99, 248, 15, 5, 12, 48,
        6, 0, 143, 130, 15, 241, 60, 165, 86, 81, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];

    fn scratch() -> Result<PathBuf, Box<dyn std::error::Error>> {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("glide-path-skins-{}-{unique}", std::process::id()));
        std::fs::create_dir(&root)?;
        Ok(root)
    }

    fn skin(root: &Path, name: &str, manifest: &str) -> std::io::Result<()> {
        let directory = root.join(name);
        std::fs::create_dir_all(&directory)?;
        std::fs::write(directory.join("skin.ron"), manifest)
    }

    fn image(root: &Path, name: &str, file: &str, bytes: &[u8]) -> std::io::Result<()> {
        let path = root.join(name).join(file);
        std::fs::create_dir_all(
            path.parent()
                .ok_or_else(|| std::io::Error::other("no parent"))?,
        )?;
        std::fs::write(path, bytes)
    }

    #[test]
    fn selection_is_persisted_and_unavailable_skins_fall_back()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = scratch()?;
        let preferences = root.join("config").join("preferences.ron");
        skin(&root, "default", "Skin(version: 10)")?;
        skin(&root, "custom", "Skin(version: 10)")?;
        let (mut skins, messages) = Skins::at(Some(root.clone()), Ok(preferences.clone()));
        assert_eq!(messages, Vec::<String>::new());
        assert_eq!(skins.names(), ["custom", "default"]);
        assert_eq!(skins.selected(), Some("default"));
        skins.select(Some("custom".to_owned()))?;
        let (mut restored, messages) = Skins::at(Some(root.clone()), Ok(preferences.clone()));
        assert_eq!(messages, Vec::<String>::new());
        assert_eq!(restored.selected(), Some("custom"));
        restored.select(None)?;
        let (none, _) = Skins::at(Some(root.clone()), Ok(preferences.clone()));
        assert_eq!(none.selected(), None);
        restored.select(Some("custom".to_owned()))?;
        std::fs::write(root.join("custom").join("skin.ron"), "Skin(version: 1)")?;
        let (fallback, messages) = Skins::at(Some(root.clone()), Ok(preferences));
        assert_eq!(fallback.selected(), Some("default"));
        assert!(
            messages
                .iter()
                .any(|message| message.contains("unsupported skin version"))
        );
        assert!(
            messages
                .iter()
                .any(|message| message.contains("saved skin 'custom'"))
        );
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn partial_skins_fall_back_per_image_without_mixing_board_geometry()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = scratch()?;
        let preferences = root.join("preferences.ron");
        skin(&root, "default", "Skin(version: 10)")?;
        skin(&root, "custom", "Skin(version: 10)")?;
        for file in [
            "pieces/dice/cpt_4.png",
            "pieces/tokens/traffic.png",
            "pieces/tokens/focus.png",
            "boards/hand.png",
        ] {
            image(&root, "default", file, PNG)?;
        }
        image(&root, "custom", "pieces/tokens/traffic.png", b"broken")?;
        image(&root, "custom", "pieces/tokens/retry.png", PNG)?;
        image(&root, "custom", "boards/hand.png", PNG)?;
        std::fs::create_dir(root.join("custom").join("pieces/tokens/focus.png"))?;
        let (mut skins, _) = Skins::at(Some(root.clone()), Ok(preferences));
        skins.select(Some("custom".to_owned()))?;
        let (art, messages) = skins.load_art(&mut Assets::<Image>::default());
        assert_eq!(
            art.skin
                .art(ArtKey::Die(Seat::Captain, 4))
                .map(|a| a.file.as_str()),
            Some("pieces/dice/cpt_4.png")
        );
        assert_eq!(
            art.skin.art(ArtKey::Traffic).map(|a| a.file.as_str()),
            Some("pieces/tokens/traffic.png")
        );
        assert_eq!(
            art.skin.art(ArtKey::Retry).map(|a| a.file.as_str()),
            Some("pieces/tokens/retry.png")
        );
        assert_eq!(
            art.skin.art(ArtKey::Focus).map(|a| a.file.as_str()),
            Some("pieces/tokens/focus.png")
        );
        assert!(art.skin.art(ArtKey::Plate(Board::Hand)).is_some());
        assert!(art.skin.plate(Board::Hand).is_none());
        assert_eq!(messages.len(), 2);
        assert!(
            messages
                .iter()
                .any(|message| message.contains("custom") && message.contains("traffic.png"))
        );
        assert!(messages.iter().any(|message| message.contains("focus.png")));
        skins.select(None)?;
        let (none, messages) = skins.load_art(&mut Assets::<Image>::default());
        assert_eq!(none.skin, Skin::default());
        assert_eq!(messages, Vec::<String>::new());
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn invalid_plate_falls_back_without_discarding_other_custom_art()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = scratch()?;
        skin(
            &root,
            "default",
            "Skin(version: 10, plates: [(board: Wind, width: 10, height: 10, anchors: [(WindPlane, Point((5, 5)))])])",
        )?;
        skin(
            &root,
            "custom",
            "Skin(version: 10, plates: [(board: Wind, width: 10, height: 10, anchors: [(WindPlane, Point((NaN, 5)))])])",
        )?;
        image(&root, "default", "boards/wind.png", PNG)?;
        image(&root, "custom", "boards/wind.png", PNG)?;
        image(&root, "custom", "pieces/tokens/retry.png", PNG)?;
        let (mut skins, messages) = Skins::at(Some(root.clone()), Ok(root.join("preferences.ron")));
        assert_eq!(messages, Vec::<String>::new());
        skins.select(Some("custom".to_owned()))?;
        let (art, messages) = skins.load_art(&mut Assets::<Image>::default());
        assert_eq!(
            art.skin
                .art(ArtKey::Plate(Board::Wind))
                .map(|a| a.file.as_str()),
            Some("boards/wind.png")
        );
        assert_eq!(
            art.skin
                .plate(Board::Wind)
                .ok_or("missing default geometry")?
                .width,
            10.0
        );
        assert!(art.skin.art(ArtKey::Retry).is_some());
        assert_eq!(messages.len(), 1);
        assert!(
            messages
                .iter()
                .any(|message| message.contains("custom") && message.contains("invalid geometry"))
        );
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn calibration_overrides_apply_to_inherited_tracks_and_invalid_ones_report_fallback()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = scratch()?;
        skin(&root, "default", crate::ui::skin::TINY_TRACK_SKIN)?;
        image(&root, "default", "tracks/approach/a.png", PNG)?;
        let custom = crate::ui::skin::TINY_TRACK_SKIN.replace(
            "traffic: (-0.5, 0, 1, 0.5)",
            "traffic: (0.25, 0.1, 0.5, 0.3)",
        );
        skin(&root, "custom", &custom)?;
        let (mut skins, messages) = Skins::at(Some(root.clone()), Ok(root.join("preferences.ron")));
        assert!(messages.is_empty(), "{messages:?}");
        skins.select(Some("custom".into()))?;
        let (art, messages) = skins.load_art(&mut Assets::<Image>::default());
        assert!(messages.is_empty(), "{messages:?}");
        let key = art
            .skin
            .id_key(IdKind::Approach, "a")
            .ok_or("inherited track")?;
        let definition = art.skin.track_image(key).ok_or("geometry")?.definition();
        assert!(matches!(definition.content,
            crate::ui::skin::track::Content::Approach { traffic: (x, _, _, _) } if (x - 0.25).abs() < 0.001));
        skin(
            &root,
            "custom",
            &custom.replace("height: 0.5", "height: 0.6"),
        )?;
        let (art, messages) = skins.load_art(&mut Assets::<Image>::default());
        assert!(
            messages
                .iter()
                .any(|message| message.contains("retaining lower-layer calibration")),
            "{messages:?}"
        );
        let key = art
            .skin
            .id_key(IdKind::Approach, "a")
            .ok_or("fallback track")?;
        assert_eq!(
            art.skin
                .track_image(key)
                .ok_or("fallback geometry")?
                .family_size(),
            (1.0, 0.5)
        );
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn illustrated_board_geometry_falls_back_as_a_unit() -> Result<(), Box<dyn std::error::Error>> {
        let root = scratch()?;
        let geometry = include_str!("../../../tests/fixtures/board-geometry.ron");
        skin(&root, "default", geometry)?;
        image(&root, "default", "boards/main.png", PNG)?;
        image(&root, "custom", "boards/main.png", PNG_2X)?;
        image(&root, "custom", "pieces/tokens/focus.png", PNG)?;
        for (manifest, expected) in [
            ("Skin(version: 10)".to_owned(), "requires board geometry"),
            (
                geometry.replace("(Axis, Point((304, 247))),", ""),
                "missing Axis",
            ),
            (
                geometry.replace("board: Main,", "board: Main, axis_step: Some(0),"),
                "axis_step",
            ),
        ] {
            skin(&root, "custom", &manifest)?;
            let (mut skins, _) = Skins::at(Some(root.clone()), Ok(root.join("preferences.ron")));
            skins.select(Some("custom".to_owned()))?;
            let mut images = Assets::<Image>::default();
            let (art, messages) = skins.load_art(&mut images);
            assert!(
                (art.skin.plate(Board::Main).ok_or("default geometry")?.width - 607.0).abs()
                    < 0.001
            );
            let (handle, _) = art
                .image(ArtKey::Plate(Board::Main))
                .ok_or("default image")?;
            assert_eq!(images.get(&handle).ok_or("image")?.width(), 1);
            assert!(art.skin.art(ArtKey::Focus).is_some());
            assert!(
                messages
                    .iter()
                    .any(|message| message.contains("custom") && message.contains(expected)),
                "{messages:?}"
            );
        }
        skin(&root, "custom", geometry)?;
        let (mut skins, _) = Skins::at(Some(root.clone()), Ok(root.join("preferences.ron")));
        skins.select(Some("custom".to_owned()))?;
        let mut images = Assets::<Image>::default();
        let (art, messages) = skins.load_art(&mut images);
        assert!(messages.is_empty(), "{messages:?}");
        let (handle, _) = art
            .image(ArtKey::Plate(Board::Main))
            .ok_or("custom image")?;
        assert_eq!(images.get(&handle).ok_or("image")?.width(), 2);
        assert!((art.skin.plate(Board::Main).ok_or("geometry")?.width - 607.0).abs() < 0.001);
        let moved = geometry.replace(
            "board: Main, width: 607, height: 850",
            "board: Main, width: 800, height: 950",
        );
        skin(&root, "custom", &moved)?;
        let (mut skins, _) = Skins::at(Some(root.clone()), Ok(root.join("preferences.ron")));
        skins.select(Some("custom".to_owned()))?;
        let (art, messages) = skins.load_art(&mut Assets::<Image>::default());
        assert!(messages.is_empty(), "{messages:?}");
        assert_eq!(
            art.skin.plate(Board::Main).ok_or("custom geometry")?.width,
            800.0
        );
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn scaled_icy_board_can_extend_beyond_main_without_falling_back()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = scratch()?;
        let geometry = include_str!("../../../tests/fixtures/board-geometry.ron");
        skin(&root, "default", geometry)?;
        skin(
            &root,
            "custom",
            &geometry.replace(
                "Skin(version: 10, plates:",
                "Skin(version: 10, component_sizes: [(Board(Icy), (804, 466))], plates:",
            ),
        )?;
        image(&root, "default", "boards/main.png", PNG)?;
        image(&root, "default", "boards/icy.png", PNG)?;
        image(&root, "custom", "boards/icy.png", PNG_2X)?;
        let (mut skins, _) = Skins::at(Some(root.clone()), Ok(root.join("preferences.ron")));
        skins.select(Some("custom".to_owned()))?;
        let (art, messages) = skins.load_art(&mut Assets::<Image>::default());
        assert!(messages.is_empty(), "{messages:?}");
        let catalogue = glide_path_rules::Catalogue::load_official(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../data"
        ))?;
        let mut view = None;
        for info in catalogue.scenarios() {
            if let Ok(scenario) = catalogue.scenario(&info.id) {
                let engine = Engine::<glide_path_rules::GlidePath>::new(scenario, 3)?.0;
                let candidate = engine.view(Seat::Captain);
                if candidate.modules.icy.is_some() {
                    view = Some(candidate);
                    break;
                }
            }
        }
        let view = view.ok_or("no icy scenario")?;
        let icy = crate::ui::skin::SkinLayout(&art.skin)
            .module_board(Board::Icy, &view)
            .ok_or("custom icy board")?;
        assert_eq!(icy.width, 804.0);
        assert_ne!(
            art.image(icy.artwork.ok_or("icy artwork")?)
                .ok_or("image")?
                .0,
            art.image(ArtKey::BoardArtwork(1)).ok_or("default image")?.0
        );
        assert_eq!(art.skin.live_diagnostics(&view), Vec::<String>::new());
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn live_board_incompatibility_uses_default_image_and_geometry()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = scratch()?;
        let geometry = include_str!("../../../tests/fixtures/board-geometry.ron");
        let extended = geometry.replace(
            "(Slot((station: Attitude, index: 0)), Point((142, 156))),",
            "(Slot((station: Attitude, index: 0)), Point((142, 156))),\n      (Slot((station: Attitude, index: 9)), Point((230, 156))),",
        );
        skin(&root, "default", &extended)?;
        skin(&root, "custom", geometry)?;
        image(&root, "default", "boards/main.png", PNG)?;
        image(&root, "custom", "boards/main.png", PNG_2X)?;
        let (mut skins, _) = Skins::at(Some(root.clone()), Ok(root.join("preferences.ron")));
        skins.select(Some("custom".to_owned()))?;
        let mut images = Assets::<Image>::default();
        let (art, messages) = skins.load_art(&mut images);
        assert!(messages.is_empty(), "{messages:?}");
        let scenario = glide_path_rules::Catalogue::load_official(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../data"
        ))?
        .scenario("S00")?;
        let mut view = Engine::<glide_path_rules::GlidePath>::new(scenario, 3)?
            .0
            .view(Seat::Captain);
        let selected = crate::ui::skin::SkinLayout(&art.skin)
            .main(&view)
            .ok_or("selected main")?;
        assert_eq!(
            images
                .get(&art.image(selected.artwork.ok_or("art")?).ok_or("image")?.0)
                .ok_or("handle")?
                .width(),
            2
        );
        let mut extra = view
            .panel
            .slots
            .iter()
            .find(|s| s.id.station == glide_path_rules::StationKind::Attitude)
            .ok_or("slot")?
            .clone();
        extra.id.index = 9;
        view.panel.slots.push(extra);
        let fallback = crate::ui::skin::SkinLayout(&art.skin)
            .main(&view)
            .ok_or("fallback main")?;
        assert!(
            fallback
                .get(crate::ui::art::Anchor::Slot(glide_path_rules::SlotId::new(
                    glide_path_rules::StationKind::Attitude,
                    9
                )))
                .is_some()
        );
        assert_eq!(
            images
                .get(&art.image(fallback.artwork.ok_or("art")?).ok_or("image")?.0)
                .ok_or("handle")?
                .width(),
            1
        );
        assert!(
            art.skin
                .live_diagnostics(&view)
                .iter()
                .any(|m| m.contains("custom") && m.contains("boards/main.png"))
        );
        view.panel.slots.last_mut().ok_or("slot")?.id.index = 10;
        assert!(crate::ui::skin::SkinLayout(&art.skin).main(&view).is_none());
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn live_module_slot_falls_back_to_default_board() -> Result<(), Box<dyn std::error::Error>> {
        let root = scratch()?;
        let geometry = include_str!("../../../tests/fixtures/board-geometry.ron");
        let extended = geometry.replace(
            "(Slot((station: Fuel, index: 0)), Point((59, 55)))",
            "(Slot((station: Fuel, index: 0)), Point((59, 55))),\n      (Slot((station: Fuel, index: 1)), Point((59, 118)))",
        );
        skin(&root, "default", &extended)?;
        skin(&root, "custom", geometry)?;
        for name in ["default", "custom"] {
            image(&root, name, "boards/main.png", PNG)?;
            image(
                &root,
                name,
                "boards/fuel.png",
                if name == "default" { PNG } else { PNG_2X },
            )?;
        }
        let (mut skins, _) = Skins::at(Some(root.clone()), Ok(root.join("preferences.ron")));
        skins.select(Some("custom".to_owned()))?;
        let mut images = Assets::<Image>::default();
        let (art, messages) = skins.load_art(&mut images);
        assert!(messages.is_empty(), "{messages:?}");
        let catalogue = glide_path_rules::Catalogue::load_official(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../data"
        ))?;
        let mut view = None;
        for info in catalogue.scenarios() {
            if let Ok(scenario) = catalogue.scenario(&info.id) {
                let candidate = Engine::<glide_path_rules::GlidePath>::new(scenario, 3)?
                    .0
                    .view(Seat::Captain);
                if candidate.modules.fuel.is_some() {
                    view = Some(candidate);
                    break;
                }
            }
        }
        let mut view = view.ok_or("no fuel scenario")?;
        let mut slot = view
            .panel
            .slots
            .iter()
            .find(|s| s.id.station == glide_path_rules::StationKind::Fuel)
            .ok_or("fuel slot")?
            .clone();
        slot.id.index = 1;
        view.panel.slots.push(slot);
        let board = crate::ui::skin::SkinLayout(&art.skin)
            .module_board(Board::Fuel, &view)
            .ok_or("fuel board")?;
        assert!(
            board
                .get(crate::ui::art::Anchor::Slot(glide_path_rules::SlotId::new(
                    glide_path_rules::StationKind::Fuel,
                    1
                )))
                .is_some()
        );
        assert_eq!(
            images
                .get(&art.image(board.artwork.ok_or("art")?).ok_or("image")?.0)
                .ok_or("handle")?
                .width(),
            1
        );
        assert!(
            art.skin
                .live_diagnostics(&view)
                .iter()
                .any(|m| m.contains("custom") && m.contains("boards/fuel.png"))
        );
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn custom_ids_resolve_independently_across_layers() -> Result<(), Box<dyn std::error::Error>> {
        let root = scratch()?;
        skin(&root, "default", crate::ui::skin::TINY_TRACK_SKIN)?;
        skin(&root, "custom", crate::ui::skin::TINY_TRACK_SKIN)?;
        let route = id_filename("Custom route")?;
        let other = id_filename("Another route")?;
        let scenario = id_filename("Custom scenario")?;
        let profile = id_filename("Brisk")?;
        image(&root, "default", &format!("tracks/approach/{route}"), PNG)?;
        image(&root, "default", &format!("scenarios/{scenario}"), PNG)?;
        image(
            &root,
            "custom",
            &format!("tracks/approach/{route}"),
            b"broken",
        )?;
        image(&root, "custom", &format!("tracks/approach/{other}"), PNG)?;
        image(&root, "custom", &format!("tracks/altitude/{profile}"), PNG)?;
        let (mut skins, _) = Skins::at(Some(root.clone()), Ok(root.join("preferences.ron")));
        skins.select(Some("custom".to_owned()))?;
        let (art, messages) = skins.load_art(&mut Assets::<Image>::default());
        for (kind, id) in [
            (IdKind::Approach, "Custom route"),
            (IdKind::Approach, "Another route"),
            (IdKind::Scenario, "Custom scenario"),
            (IdKind::Altitude, "Brisk"),
        ] {
            assert!(art.skin.id_key(kind, id).is_some(), "{kind:?} {id}");
        }
        assert_ne!(
            art.skin.id_key(IdKind::Approach, "Custom route"),
            art.skin.id_key(IdKind::Approach, "Another route")
        );
        assert!(art.skin.id_key(IdKind::Scenario, "Custom route").is_none());
        assert_eq!(messages.len(), 1);
        assert!(
            messages
                .iter()
                .any(|message| message.contains("cannot decode"))
        );
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn preference_errors_are_reported_without_discarding_session_selection()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = scratch()?;
        skin(&root, "default", "Skin(version: 10)")?;
        let preferences = root.join("preferences.ron");
        std::fs::write(&preferences, "not valid RON")?;
        let (mut skins, messages) = Skins::at(Some(root.clone()), Ok(preferences.clone()));
        assert!(
            messages
                .iter()
                .any(|message| message.contains("cannot parse"))
        );
        assert_eq!(skins.selected(), Some("default"));
        let blocker = root.join("not-a-directory");
        std::fs::write(&blocker, b"preserve")?;
        skins.preferences = Ok(blocker.join("preferences.ron"));
        assert!(skins.select(None).is_err());
        assert_eq!(skins.selected(), Some("default"));
        assert_eq!(std::fs::read(&blocker)?, b"preserve");
        assert_eq!(std::fs::read_to_string(preferences)?, "not valid RON");
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn menu_selection_applies_and_persists_even_when_unchanged()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = scratch()?;
        let preferences = root.join("preferences.ron");
        skin(&root, "default", "Skin(version: 10)")?;
        skin(&root, "custom", "Skin(version: 10)")?;
        image(&root, "custom", "pieces/tokens/retry.png", PNG)?;
        let (skins, _) = Skins::at(Some(root.clone()), Ok(preferences.clone()));
        let mut images = Assets::<Image>::default();
        let (art, _) = skins.load_art(&mut images);
        let mut menu = GpMenu::new_menu();
        menu.spec_mut().set_skins(skins.names(), skins.selected());
        menu.show(Screen::Options);
        let mut app = App::new();
        app.insert_resource(Shared(std::sync::Mutex::new(State::new(menu))));
        app.insert_resource(skins);
        app.insert_resource(art);
        app.insert_resource(images);
        app.init_resource::<Clipboard>();
        app.add_message::<AppExit>();
        app.add_observer(on_activate);
        app.add_systems(Update, sync_skin_selection);
        let left = app
            .world_mut()
            .spawn(UiAction::Choose { item: 1, option: 1 })
            .id();
        let forward = app.world_mut().spawn(UiAction::MenuItem(1)).id();
        let none = app
            .world_mut()
            .spawn(UiAction::Choose { item: 1, option: 0 })
            .id();
        app.world_mut().trigger(Activate { entity: left });
        app.update();
        assert!(
            app.world()
                .resource::<SkinArt>()
                .skin
                .art(ArtKey::Retry)
                .is_some()
        );
        assert_eq!(
            ron::from_str::<Preferences>(&std::fs::read_to_string(&preferences)?)?.skin,
            Some("custom".to_owned())
        );
        app.world_mut().trigger(Activate { entity: forward });
        app.update();
        assert_eq!(app.world().resource::<Skins>().selected(), Some("default"));
        app.world_mut().trigger(Activate { entity: forward });
        app.update();
        assert_eq!(app.world().resource::<SkinArt>().skin, Skin::default());
        std::fs::remove_file(&preferences)?;
        app.world_mut().trigger(Activate { entity: none });
        app.update();
        assert_eq!(
            ron::from_str::<Preferences>(&std::fs::read_to_string(&preferences)?)?.skin,
            None
        );
        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}
