//! Skins: hand-drawn art in place of the code-drawn look, one piece at a time.
//!
//! `assets/skin/skin.ron` lists images for art keys (a die face, a route tile, a board's plate)
//! and, for hand-drawn plates, the anchors on them. Anything the skin does not name stays
//! code-drawn. A plate's anchors replace the code layout of its board only when they cover
//! every anchor the code layout has for the data at hand; otherwise the board falls back to
//! the code layout (and the tests name the missing anchors). Sliding track plates must also
//! match the code geometry so the spaces stay aligned with the frame.
//!
//! ```ron
//! Skin(
//!     art: [
//!         (key: Die(Captain, 4), file: "pieces/die_cpt_4.png", label: false),
//!         (key: Plate(Instruments), file: "boards/instruments.png"),
//!     ],
//!     plates: [
//!         (board: Instruments, width: 424, height: 156, anchors: [
//!             (TiltDial, (304, 8, 112, 112)),
//!         ]),
//!     ],
//! )
//! ```

use std::path::Path;

use glide_path_rules::{CockpitView, Descent, Panel, Route};
use serde::Deserialize;

use super::art::{Anchor, ArtKey, Board};
use super::layout::{BoardLayout, CodeLayout, Layout, Rect, Row};

/// The skin file, under the assets folder.
pub(crate) const SKIN_FILE: &str = "skin/skin.ron";

/// An image for an art key.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct ArtDef {
    pub(crate) key: ArtKey,
    /// The PNG, relative to the skin folder.
    pub(crate) file: String,
    /// Whether the element's text still shows on the image (a die face with pips does not
    /// need its number; a slot's allowed values do).
    #[serde(default = "shows_label")]
    pub(crate) label: bool,
}

const fn shows_label() -> bool {
    true
}

/// A hand-drawn plate's size and anchors, in board pixels (the image may be larger; it is
/// scaled to the plate).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub(crate) struct PlateDef {
    pub(crate) board: Board,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) anchors: Vec<(Anchor, (f32, f32, f32, f32))>,
}

impl PlateDef {
    fn layout(&self) -> BoardLayout {
        let anchors: Vec<(Anchor, Rect)> = self
            .anchors
            .iter()
            .map(|(anchor, (x, y, w, h))| (*anchor, Rect::new(*x, *y, *w, *h)))
            .collect();
        BoardLayout::plate(self.board, self.width, self.height, &anchors)
    }
}

/// The skin: which art is hand-drawn, and the anchors of hand-drawn plates.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub(crate) struct Skin {
    #[serde(default)]
    pub(crate) art: Vec<ArtDef>,
    #[serde(default)]
    pub(crate) plates: Vec<PlateDef>,
}

impl Skin {
    /// Read and check a skin; `Err` says what is wrong.
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let skin: Self = ron::from_str(text).map_err(|e| format!("{SKIN_FILE}: {e}"))?;
        skin.check()?;
        Ok(skin)
    }

    /// The skin in `assets` (empty if there is no skin file), with every file it names
    /// checked.
    pub(crate) fn load(assets: &Path) -> Result<Self, String> {
        let path = assets.join(SKIN_FILE);
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Ok(Self::default());
        };
        let skin = Self::parse(&text)?;
        for art in &skin.art {
            if !assets.join("skin").join(&art.file).is_file() {
                return Err(format!("{SKIN_FILE}: {:?}: no file {}", art.key, art.file));
            }
        }
        Ok(skin)
    }

    /// The skin among `files` (paths relative to the skin folder, with their contents), as
    /// built into the binary; empty if there is no `skin.ron`.
    #[cfg_attr(
        not(any(feature = "embed-assets", test)),
        expect(
            dead_code,
            reason = "only a binary with the skin built in reads it this way"
        )
    )]
    pub(crate) fn from_files(files: &[(&str, &[u8])]) -> Result<Self, String> {
        let Some((_, text)) = files.iter().find(|(name, _)| *name == "skin.ron") else {
            return Ok(Self::default());
        };
        let text = std::str::from_utf8(text).map_err(|e| format!("{SKIN_FILE}: {e}"))?;
        let skin = Self::parse(text)?;
        for art in &skin.art {
            if !files.iter().any(|(name, _)| *name == art.file) {
                return Err(format!("{SKIN_FILE}: {:?}: no file {}", art.key, art.file));
            }
        }
        Ok(skin)
    }

    fn check(&self) -> Result<(), String> {
        for (n, art) in self.art.iter().enumerate() {
            if self
                .art
                .iter()
                .skip(n + 1)
                .any(|other| other.key == art.key)
            {
                return Err(format!("{SKIN_FILE}: {:?} is listed twice", art.key));
            }
            let png = Path::new(&art.file)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("png"));
            if !png {
                return Err(format!("{SKIN_FILE}: {} is not a PNG", art.file));
            }
        }
        for (n, plate) in self.plates.iter().enumerate() {
            let name = format!("{SKIN_FILE}: the {:?} plate", plate.board);
            if self
                .plates
                .iter()
                .skip(n + 1)
                .any(|p| p.board == plate.board)
            {
                return Err(format!("{name} is listed twice"));
            }
            if self.art(ArtKey::Plate(plate.board)).is_none() {
                return Err(format!(
                    "{name} has no image (add Plate({:?}))",
                    plate.board
                ));
            }
            let whole = Rect::new(0.0, 0.0, plate.width, plate.height);
            for (k, (anchor, (x, y, w, h))) in plate.anchors.iter().enumerate() {
                if plate.anchors.iter().skip(k + 1).any(|(a, _)| a == anchor) {
                    return Err(format!("{name}: {anchor:?} is listed twice"));
                }
                if !Rect::new(*x, *y, *w, *h).inside(&whole) {
                    return Err(format!("{name}: {anchor:?} lies outside the plate"));
                }
            }
        }
        Ok(())
    }

    /// The image for `key`, if the skin has one.
    pub(crate) fn art(&self, key: ArtKey) -> Option<&ArtDef> {
        self.art.iter().find(|art| art.key == key)
    }

    /// The hand-drawn plate of `board`, if the skin has one.
    pub(crate) fn plate(&self, board: Board) -> Option<BoardLayout> {
        self.plates
            .iter()
            .find(|plate| plate.board == board)
            .map(PlateDef::layout)
    }
}

#[cfg(feature = "bevy")]
/// Where the assets are: `GLIDE_PATH_ASSETS`, else `assets` next to the program, else the
/// crate's `assets` folder (running from a build).
pub(crate) fn assets_root() -> std::path::PathBuf {
    if let Some(dir) = std::env::var_os("GLIDE_PATH_ASSETS") {
        return std::path::PathBuf::from(dir);
    }
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("assets")));
    match beside {
        Some(dir) if dir.is_dir() => dir,
        _ => Path::new(env!("CARGO_MANIFEST_DIR")).join("assets"),
    }
}

/// Anchors from the skin's plates where they cover the board, else from the code layout.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SkinLayout<'a>(pub(crate) &'a Skin);

impl SkinLayout<'_> {
    fn choose(self, code: BoardLayout) -> BoardLayout {
        match self.0.plate(code.board) {
            Some(plate) if plate.missing(&code).is_empty() => plate,
            _ => code,
        }
    }

    fn choose_track(self, code: BoardLayout) -> BoardLayout {
        match self.0.plate(code.board) {
            Some(plate)
                if (plate.width - code.width).abs() < 0.001
                    && (plate.height - code.height).abs() < 0.001
                    && code
                        .anchors()
                        .iter()
                        .all(|(anchor, rect)| plate.get(*anchor) == Some(*rect)) =>
            {
                plate
            }
            _ => code,
        }
    }
}

impl Layout for SkinLayout<'_> {
    fn main(&self, view: &CockpitView) -> Option<BoardLayout> {
        self.0.art(ArtKey::Plate(Board::Main))?;
        Some(CodeLayout::main_board(view))
    }
    fn module_board(&self, board: Board, view: &CockpitView) -> Option<BoardLayout> {
        self.0.art(ArtKey::Plate(board))?;
        CodeLayout::module_board(board, view)
    }
    fn track_frame(&self) -> BoardLayout {
        self.choose_track(CodeLayout.track_frame())
    }

    fn route(&self, route: &Route) -> BoardLayout {
        self.choose_track(CodeLayout.route(route))
    }
    fn approach_art(&self, id: &str) -> Option<ArtKey> {
        let (sheet, column) = artwork_id(id, "ART-R")?;
        let key = ArtKey::ApproachTrack(sheet, column);
        self.0.art(key).map(|_| key)
    }
    fn scenario_art(&self, id: &str) -> Option<ArtKey> {
        let (sheet, column) = artwork_id(id, "ART-S")?;
        let key = ArtKey::ScenarioArtwork(sheet, column);
        self.0.art(key).map(|_| key)
    }
    fn route_overview(&self, route: &Route) -> BoardLayout {
        self.choose(CodeLayout.route_overview(route))
    }

    fn descent(&self, descent: &Descent) -> BoardLayout {
        self.choose_track(CodeLayout.descent(descent))
    }

    fn panel(&self, panel: &Panel) -> BoardLayout {
        self.choose(CodeLayout.panel(panel))
    }

    fn hand(&self, dice: usize) -> BoardLayout {
        self.choose(CodeLayout.hand(dice))
    }

    fn instruments(&self, focus: usize, retry: usize) -> BoardLayout {
        self.choose(CodeLayout.instruments(focus, retry))
    }

    fn modules(&self, rows: &[Row]) -> BoardLayout {
        self.choose(CodeLayout.modules(rows))
    }
}

fn artwork_id(id: &str, prefix: &str) -> Option<(u8, u8)> {
    let (sheet, column) = id.strip_prefix(prefix)?.split_once('-')?;
    if sheet.len() != 1 || column.len() != 2 {
        return None;
    }
    Some((sheet.parse().ok()?, column.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use glide_path_rules::{Action, Catalogue, GlidePath, Seat};
    use tabletop_core::Engine;
    use tabletop_core::choice::ActionTree;

    use super::*;
    use crate::ui::scene::{self, Input, Scene};

    fn bundled() -> Result<Skin, String> {
        Skin::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("assets"))
    }

    /// The code-laid-out scene of each bundled scenario, for both pilots, at the first
    /// placement.
    fn scenes() -> Result<Vec<(String, Scene)>, String> {
        let catalogue = Catalogue::bundled().map_err(|e| e.to_string())?;
        let mut scenes = Vec::new();
        for info in catalogue.scenarios() {
            let scenario = catalogue.scenario(&info.id).map_err(|e| e.to_string())?;
            let (mut engine, _) =
                Engine::<GlidePath>::new(scenario, 5).map_err(|e| e.to_string())?;
            for seat in Seat::ALL {
                engine
                    .submit(seat, Action::Ready, Duration::ZERO)
                    .map_err(|e| e.to_string())?;
            }
            for seat in Seat::ALL {
                let view = engine.view(seat);
                let choices = view.options(&[]);
                let input = Input {
                    view: &view,
                    choices: &choices,
                    steps: &[],
                    marked: &[],
                };
                scenes.push((
                    format!("{} {seat}", info.id),
                    scene::build(input, &CodeLayout),
                ));
            }
        }
        Ok(scenes)
    }

    #[test]
    fn the_bundled_skin_is_valid() -> Result<(), String> {
        let skin = bundled()?;
        assert_ne!(skin.art, Vec::<ArtDef>::new());
        Ok(())
    }

    #[test]
    fn bundled_artwork_is_mapped_for_every_transcribed_scenario() -> Result<(), String> {
        let skin = bundled()?;
        let layout = SkinLayout(&skin);
        let catalogue = Catalogue::bundled().map_err(|e| e.to_string())?;
        let mut count = 0;
        for info in catalogue.scenarios() {
            let scenario = catalogue.scenario(&info.id).map_err(|e| e.to_string())?;
            if info.id.starts_with("ART-S") {
                assert!(layout.scenario_art(&scenario.id).is_some(), "{}", info.id);
                assert!(
                    layout.approach_art(&scenario.route.id).is_some(),
                    "{}",
                    info.id
                );
                count += 1;
            } else {
                assert!(layout.scenario_art(&scenario.id).is_none());
                assert!(layout.approach_art(&scenario.route.id).is_none());
            }
        }
        assert_eq!(count, 55);
        assert!(layout.approach_art("ART-R1-99").is_none());
        assert!(layout.scenario_art("ART-S1-1").is_none());
        assert!(
            SkinLayout(&Skin::default())
                .scenario_art("ART-S1-01")
                .is_none()
        );
        Ok(())
    }

    #[test]
    fn sliding_track_plates_cannot_change_window_geometry() {
        let code = CodeLayout.track_frame();
        let anchors = code
            .anchors()
            .iter()
            .skip(1)
            .map(|(anchor, rect)| (*anchor, (rect.x + 1.0, rect.y, rect.w, rect.h)))
            .collect();
        let skin = Skin {
            plates: vec![PlateDef {
                board: Board::TrackFrame,
                width: code.width,
                height: code.height,
                anchors,
            }],
            ..Skin::default()
        };
        assert_eq!(SkinLayout(&skin).track_frame(), code);
    }

    #[test]
    fn bundled_plates_have_every_anchor_the_rules_need() -> Result<(), String> {
        let skin = bundled()?;
        for (name, scene) in scenes()? {
            for board in scene.boards() {
                if let Some(plate) = skin.plate(board.layout.board) {
                    let missing = plate.missing(&board.layout);
                    assert!(
                        missing.is_empty(),
                        "{name}: the {:?} plate lacks {missing:?}",
                        board.layout.board
                    );
                }
            }
        }
        Ok(())
    }

    #[test]
    fn every_key_a_scene_uses_is_in_the_catalogue() -> Result<(), String> {
        let all = ArtKey::all();
        for (name, scene) in scenes()? {
            for board in scene.boards() {
                for element in &board.elements {
                    assert!(all.contains(&element.art), "{name}: {:?}", element.art);
                }
            }
        }
        Ok(())
    }

    /// Information only: which keys are hand-drawn (`cargo test coverage -- --nocapture`).
    #[test]
    fn coverage_report() -> Result<(), String> {
        let skin = bundled()?;
        let all = ArtKey::all();
        let (drawn, code): (Vec<ArtKey>, Vec<ArtKey>) =
            all.iter().partition(|key| skin.art(**key).is_some());
        println!("Hand-drawn: {} of {} art keys", drawn.len(), all.len());
        for key in &drawn {
            println!("  {key:?}");
        }
        println!("Code-drawn: {}", code.len());
        let plates: Vec<String> = skin
            .plates
            .iter()
            .map(|p| format!("{:?}", p.board))
            .collect();
        println!("Hand-drawn plates: {}", plates.join(", "));
        assert_eq!(drawn.len() + code.len(), all.len());
        Ok(())
    }

    #[test]
    fn mistakes_in_a_skin_are_reported() -> Result<(), String> {
        let cases = [
            (
                "Skin(art: [(key: NoSuchKey, file: \"a.png\")])",
                "NoSuchKey",
            ),
            (
                "Skin(art: [(key: Plane, file: \"a.png\"), (key: Plane, file: \"b.png\")])",
                "twice",
            ),
            ("Skin(art: [(key: Plane, file: \"a.jpg\")])", "PNG"),
            (
                "Skin(plates: [(board: Hand, width: 10, height: 10, anchors: [])])",
                "no image",
            ),
            (
                "Skin(art: [(key: Plate(Hand), file: \"h.png\")], plates: [(board: Hand, \
                 width: 10, height: 10, anchors: [(HandDie(0), (5, 5, 20, 20))])])",
                "outside",
            ),
        ];
        for (text, expected) in cases {
            let error = Skin::parse(text)
                .err()
                .ok_or_else(|| format!("accepted: {text}"))?;
            assert!(error.contains(expected), "{error}");
        }
        assert_eq!(Skin::parse("Skin()"), Ok(Skin::default()));
        Ok(())
    }

    #[test]
    fn a_built_in_skin_reads_its_files_from_memory() -> Result<(), String> {
        let ron = b"Skin(art: [(key: Plane, file: \"pieces/plane.png\")])".as_slice();
        let png = b"not checked here".as_slice();
        let skin = Skin::from_files(&[("skin.ron", ron), ("pieces/plane.png", png)])?;
        assert!(skin.art(ArtKey::Plane).is_some());
        let missing = Skin::from_files(&[("skin.ron", ron)])
            .err()
            .ok_or("accepted")?;
        assert!(missing.contains("no file"), "{missing}");
        assert_eq!(Skin::from_files(&[]), Ok(Skin::default()));
        Ok(())
    }

    #[cfg(feature = "embed-assets")]
    #[test]
    fn prepared_images_decode_and_match_embedded_files() -> Result<(), String> {
        use bevy::asset::RenderAssetUsages;
        use bevy::image::{CompressedImageFormats, Image, ImageSampler, ImageType};

        let files: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/embedded_skin.rs"));
        assert_eq!(bundled()?, Skin::from_files(files)?);
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/skin");
        let mut count = 0;
        let mut headers = 0;
        for (name, embedded) in files {
            if !name.starts_with("prepared/") {
                continue;
            }
            count += 1;
            let external = std::fs::read(assets.join(name)).map_err(|error| error.to_string())?;
            assert_eq!(external, *embedded, "{name}");
            let image = Image::from_buffer(
                embedded,
                ImageType::Extension("png"),
                CompressedImageFormats::NONE,
                true,
                ImageSampler::Default,
                RenderAssetUsages::default(),
            )
            .map_err(|error| format!("{name}: {error}"))?;
            if name.starts_with("prepared/scenario/") {
                headers += 1;
                let size = image.texture_descriptor.size;
                assert_eq!((size.width, size.height), (173, 35), "{name}");
            }
        }
        assert!(count > 0, "no prepared images were embedded");
        assert_eq!(headers, 55);
        Ok(())
    }

    #[test]
    fn a_plate_is_used_only_when_it_covers_the_board() -> Result<(), String> {
        let code = CodeLayout.hand(2);
        let anchors: Vec<String> = code
            .anchors()
            .iter()
            .skip(1)
            .map(|(anchor, r)| format!("({anchor:?}, ({}, {}, {}, {}))", r.x, r.y, r.w, r.h))
            .collect();
        let text = format!(
            "Skin(art: [(key: Plate(Hand), file: \"h.png\")], plates: [(board: Hand, \
             width: {}, height: {}, anchors: [{}])])",
            code.width,
            code.height,
            anchors.join(", ")
        );
        let skin = Skin::parse(&text)?;
        let layout = SkinLayout(&skin);
        assert_eq!(layout.hand(2), skin.plate(Board::Hand).ok_or("no plate")?);
        // Three dice need an anchor the plate does not have.
        assert_eq!(layout.hand(3), CodeLayout.hand(3));
        Ok(())
    }
}
