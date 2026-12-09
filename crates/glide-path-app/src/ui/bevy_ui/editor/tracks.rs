//! Preview-only track choices and movement through the board's openings.

use bevy::prelude::*;

use super::sizing::Asset;
use super::{Action, Editor, SkinArt, Target, button, calibration, cycle, row, text};
use crate::ui::art::Anchor;
use crate::ui::layout::{Rect, track_offset};
use crate::ui::skin::{ComponentKind, TrackImage};

const WINDOWS: [Anchor; 2] = [Anchor::ApproachWindow, Anchor::DescentWindow];

#[derive(Debug, Default)]
pub(super) struct Previews {
    approach: Preview,
    descent: Preview,
}

#[derive(Debug, Default)]
struct Preview {
    asset: usize,
    space: usize,
}

impl Previews {
    fn get(&self, window: Anchor) -> Option<&Preview> {
        match window {
            Anchor::ApproachWindow => Some(&self.approach),
            Anchor::DescentWindow => Some(&self.descent),
            _ => None,
        }
    }

    fn get_mut(&mut self, window: Anchor) -> Option<&mut Preview> {
        match window {
            Anchor::ApproachWindow => Some(&mut self.approach),
            Anchor::DescentWindow => Some(&mut self.descent),
            _ => None,
        }
    }
}

pub(super) fn selected_window(editor: &Editor) -> Option<Anchor> {
    if editor.calibration_screen {
        return Some(calibration::window(editor));
    }
    let Target::Anchor(index) = editor.target()? else {
        return None;
    };
    let plate = editor.document.skin.plates.get(editor.board)?;
    let (anchor, _) = plate.anchors.get(index)?;
    WINDOWS.contains(anchor).then_some(*anchor)
}

fn assets(editor: &Editor, window: Anchor) -> Vec<&Asset> {
    editor
        .assets
        .iter()
        .filter(|asset| {
            matches!(
                (window, asset.kind),
                (Anchor::ApproachWindow, ComponentKind::ApproachTrack)
                    | (Anchor::DescentWindow, ComponentKind::AltitudeTrack)
            ) && (editor.calibration_screen || calibration::geometry(editor, asset).is_ok())
        })
        .collect()
}

pub(super) fn selected_asset(editor: &Editor, window: Anchor) -> Option<&Asset> {
    assets(editor, window)
        .get(editor.track_previews.get(window)?.asset)
        .copied()
}

pub(super) fn space(editor: &Editor, window: Anchor) -> usize {
    let index = editor
        .track_previews
        .get(window)
        .map_or(0, |state| state.space);
    selected_asset(editor, window)
        .and_then(|asset| calibration::geometry(editor, asset).ok())
        .and_then(|track| track.space_count())
        .map_or(0, |rows| index.min(rows.saturating_sub(1)))
}

struct Sample<'a> {
    asset: &'a Asset,
    rect: Rect,
    space: usize,
    track: TrackImage,
}

fn sample(editor: &Editor, window: Anchor) -> Option<Sample<'_>> {
    let plate = editor.document.skin.plates.get(editor.board)?;
    let opening = plate.layout().get(window)?;
    let state = editor.track_previews.get(window)?;
    let asset = selected_asset(editor, window)?;
    let track = calibration::geometry(editor, asset).ok()?;
    let index = state.space.min(track.space_count()?.saturating_sub(1));
    let cell = track.preview_space(index)?;
    let mut source = editor.asset_context.clone();
    source.track_images.retain(|(key, _)| *key != asset.art);
    source.track_images.push((asset.art, track.clone()));
    let size = editor
        .document
        .skin
        .preview_rect(&source, asset.art, Rect::new(0.0, 0.0, 0.0, 0.0));
    let (board_w, board_h) = editor.document.skin.board_size(plate.board);
    let width = size.w * plate.width / board_w;
    let height = size.h * plate.height / board_h;
    let (reference_w, _) = track.family_size();
    let sx = width / reference_w;
    let sy = height / track.image_height()?;
    let cell = Rect::new(cell.x * sx, cell.y * sy, cell.w * sx, cell.h * sy);
    let (x, y) = track_offset(opening, cell);
    Some(Sample {
        asset,
        rect: Rect::new(x, y, width, height),
        space: index,
        track,
    })
}

pub(super) fn controls(parent: &mut ChildSpawnerCommands, editor: &Editor) {
    let Some(window) = selected_window(editor) else {
        return;
    };
    parent.spawn(text("Preview selection (not saved)", 15.0));
    if let Some(asset) = selected_asset(editor, window) {
        parent.spawn(text(&asset.file, 13.0));
        parent.spawn(row()).with_children(|buttons| {
            buttons.spawn(button(Action::TrackAsset(-1), "Previous track"));
            buttons.spawn(button(Action::TrackAsset(1), "Next track"));
        });
        if let Ok(track) = calibration::geometry(editor, asset) {
            parent.spawn(text(
                format!(
                    "Space {} / {}",
                    space(editor, window).min(track.space_count().unwrap_or(1) - 1) + 1,
                    track.space_count().unwrap_or(0)
                ),
                13.0,
            ));
        }
        parent.spawn(row()).with_children(|buttons| {
            buttons.spawn(button(Action::TrackStep(-1), "Track up"));
            buttons.spawn(button(Action::TrackStep(1), "Track down"));
        });
    } else {
        parent.spawn(text(
                "No calibrated track artwork available.\nCheck track_layouts and artwork diagnostics.",
                13.0,
            )).insert(TextColor(super::ERROR_COLOR));
    }
}

pub(super) fn activate(editor: &mut Editor, action: Action) {
    let Some(window) = selected_window(editor) else {
        return;
    };
    let available = assets(editor, window);
    let count = available.len();
    let rows = editor
        .track_previews
        .get(window)
        .and_then(|state| available.get(state.asset))
        .and_then(|asset| calibration::geometry(editor, asset).ok())
        .and_then(|track| track.space_count());
    let Some(state) = editor.track_previews.get_mut(window) else {
        return;
    };
    match action {
        Action::TrackAsset(direction) if count > 0 => {
            state.asset = cycle(state.asset, count, direction);
            state.space = 0;
        }
        Action::TrackStep(direction) => {
            if let Some(rows) = rows {
                state.space = state.space.min(rows - 1);
                state.space = if direction < 0 {
                    state.space.saturating_sub(1)
                } else {
                    state.space.saturating_add(1).min(rows - 1)
                };
            }
        }
        _ => {}
    }
}

fn visible(editor: &Editor, window: Anchor) -> bool {
    !editor.sizing_screen
        && !editor.calibration_screen
        && (editor.show_all || (editor.samples && selected_window(editor) == Some(window)))
}

pub(super) fn bounds(editor: &Editor) -> Option<Rect> {
    WINDOWS
        .into_iter()
        .filter(|window| visible(editor, *window))
        .filter_map(|window| {
            sample(editor, window).map(|sample| {
                attachments(editor, &sample)
                    .into_iter()
                    .fold(sample.rect, Rect::union)
            })
        })
        .reduce(Rect::union)
}

fn attachments(editor: &Editor, sample: &Sample<'_>) -> Vec<Rect> {
    let Some(row_top) = sample.track.row_top(sample.space) else {
        return Vec::new();
    };
    let Some(height) = sample.track.image_height() else {
        return Vec::new();
    };
    let sx = sample.rect.w / sample.track.family_size().0;
    let sy = sample.rect.h / height;
    calibration::row_tokens(editor, &sample.track)
        .into_iter()
        .map(|token| {
            Rect::new(
                sample.rect.x + token.x * sx,
                sample.rect.y + (row_top + token.y) * sy,
                token.w * sx,
                token.h * sy,
            )
        })
        .collect()
}

pub(super) fn draw(drawing: &mut ChildSpawnerCommands, editor: &Editor, art: &SkinArt) {
    for window in WINDOWS {
        if visible(editor, window)
            && let Some(sample) = sample(editor, window)
            && let Some((image, _)) = art.image(sample.asset.art)
        {
            super::draw_scaled_image(drawing, editor, sample.asset.art, image, sample.rect, 0.0);
            for token in attachments(editor, &sample) {
                calibration::draw_token(
                    drawing,
                    editor,
                    art,
                    calibration::token_for(editor, sample.track.definition().kind()),
                    token,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use bevy::input_focus::InputFocus;
    use bevy::ui_widgets::Activate;
    use glide_path_rules::{Catalogue, GlidePath, Seat};
    use tabletop_core::Engine;

    use super::*;
    use crate::ui::art::{ArtKey, Board};
    use crate::ui::asset_paths::IdKind;
    use crate::ui::scene::{self, Input};
    use crate::ui::skin::editor::{Document, targets};
    use crate::ui::skin::{ArtDef, Skin, SkinLayout};

    fn editor() -> Result<Editor, String> {
        let document = Document::open(Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/board-geometry.ron"
        )))?;
        let mut editor = Editor::new(document, String::new());
        editor.document.skin.track_widths = vec![
            (crate::ui::skin::track::Kind::Approach, 200.0),
            (crate::ui::skin::track::Kind::Altitude, 150.0),
        ];
        let mut source = editor.document.skin.clone();
        for (kind, id, height) in [
            (IdKind::Approach, "a", 303),
            (IdKind::Approach, "b", 495),
            (IdKind::Altitude, "c", 720),
        ] {
            source.add_id(kind, id.to_owned(), format!("{id}.png"));
            let key = source.id_key(kind, id).ok_or("track key")?;
            let geometry = source
                .image_geometry(kind, id, 173, height)?
                .ok_or("geometry")?;
            source
                .track_images
                .retain(|(candidate, _)| *candidate != key);
            source.track_images.push((key, geometry));
        }
        source.add_id(IdKind::Approach, "uncalibrated".into(), "raw.png".into());
        source
            .track_images
            .retain(|(key, _)| *key != ArtKey::ApproachTrack(3));
        editor.assets = super::super::sizing::catalogue(&source);
        editor.asset_context = source;
        select(&mut editor, Anchor::ApproachWindow)?;
        Ok(editor)
    }

    fn select(editor: &mut Editor, window: Anchor) -> Result<(), String> {
        let plate = editor
            .document
            .skin
            .plates
            .get(editor.board)
            .ok_or("board")?;
        editor.selected = targets(plate)
                .iter()
                .position(|target| {
                    matches!(target, Target::Anchor(i) if plate.anchors.get(*i).is_some_and(|(anchor, _)| *anchor == window))
                })
                .ok_or("window target")?;
        editor.selection_changed();
        Ok(())
    }

    #[test]
    fn controls_cycle_tracks_clamp_movement_and_preserve_document_and_zoom()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut editor = editor()?;
        editor.zoom = 2.5;
        editor.pan = Vec2::new(17.0, -23.0);
        let before = editor.document.text()?;
        let mut app = App::new();
        app.insert_resource(editor)
            .init_resource::<InputFocus>()
            .add_message::<AppExit>()
            .add_observer(super::super::activate);
        let up = app.world_mut().spawn(Action::TrackStep(-1)).id();
        let down = app.world_mut().spawn(Action::TrackStep(1)).id();
        let next = app.world_mut().spawn(Action::TrackAsset(1)).id();
        let previous = app.world_mut().spawn(Action::TrackAsset(-1)).id();
        let current = |app: &App| {
            sample(app.world().resource::<Editor>(), Anchor::ApproachWindow)
                .map(|s| {
                    (
                        s.asset.file.clone(),
                        s.space,
                        s.track.space_count().unwrap_or(0),
                        s.rect,
                    )
                })
                .ok_or("missing preview")
        };
        let first = current(&app)?;
        assert_eq!((&first.0, first.1, first.2), (&"a.png".to_owned(), 0, 3));
        app.world_mut().trigger(Activate { entity: up });
        assert_eq!(current(&app)?, first);
        app.world_mut().trigger(Activate { entity: down });
        assert!((current(&app)?.3.y - first.3.y - 96.0 * 200.0 / 173.0).abs() < 0.001);
        for _ in 0..8 {
            app.world_mut().trigger(Activate { entity: down });
        }
        let last = current(&app)?;
        assert_eq!(last.1, 2);
        app.world_mut().trigger(Activate { entity: down });
        assert_eq!(current(&app)?, last);
        app.world_mut().trigger(Activate { entity: next });
        assert_eq!(current(&app)?.0, "b.png");
        assert_eq!((current(&app)?.1, current(&app)?.2), (0, 5));
        app.world_mut().trigger(Activate { entity: next });
        assert_eq!(current(&app)?.0, "a.png");
        app.world_mut().trigger(Activate { entity: previous });
        assert_eq!(current(&app)?.0, "b.png");
        app.world_mut().trigger(Activate { entity: previous });
        assert_eq!(current(&app)?.0, "a.png");
        select(
            &mut app.world_mut().resource_mut::<Editor>(),
            Anchor::DescentWindow,
        )?;
        app.world_mut().trigger(Activate { entity: down });
        let editor = app.world().resource::<Editor>();
        assert_eq!(
            sample(editor, Anchor::DescentWindow)
                .ok_or("altitude")?
                .space,
            1
        );
        assert_eq!(
            sample(editor, Anchor::ApproachWindow)
                .ok_or("approach")?
                .space,
            0
        );
        assert_eq!(editor.zoom, 2.5);
        assert_eq!(editor.pan, Vec2::new(17.0, -23.0));
        assert_eq!(editor.document.text()?, before);
        Ok(())
    }

    #[test]
    fn previews_match_live_track_artwork_at_every_space_and_board_scale()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut editor = editor()?;
        let catalogue =
            Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))?;
        let mut view = Engine::<GlidePath>::new(catalogue.scenario("S00")?, 3)?
            .0
            .view(Seat::Captain);
        view.route.id = "a".into();
        let segment = view.route.segments.first().ok_or("segment")?.clone();
        view.route.segments.resize(3, segment);
        view.descent.id = "c".into();
        let step = view.descent.steps.first().ok_or("altitude step")?.clone();
        view.descent.steps.resize(7, step);
        for (width, height) in [(607.0, 850.0), (910.5, 680.0)] {
            editor
                .document
                .skin
                .component_sizes
                .retain(|(kind, _)| *kind != ComponentKind::Board(Board::Main));
            editor
                .document
                .skin
                .component_sizes
                .push((ComponentKind::Board(Board::Main), (width, height)));
            let mut skin = editor.asset_context.clone();
            skin.component_sizes
                .clone_from(&editor.document.skin.component_sizes);
            skin.art.push(ArtDef {
                key: ArtKey::Plate(Board::Main),
                file: "main.png".into(),
                label: false,
            });
            for index in 0..7 {
                view.route.current = index.min(2);
                view.descent.current = index;
                editor.track_previews.approach.space = view.route.current;
                editor.track_previews.descent.space = index;
                let scene = scene::build(
                    Input {
                        view: &view,
                        choices: &[],
                        steps: &[],
                        marked: &[],
                    },
                    &SkinLayout(&skin),
                );
                assert!(scene.main.is_some());
                for (window, board, anchor) in [
                    (
                        Anchor::ApproachWindow,
                        &scene.route,
                        Anchor::ApproachArtwork,
                    ),
                    (
                        Anchor::DescentWindow,
                        &scene.descent,
                        Anchor::AltitudeArtwork,
                    ),
                ] {
                    let preview = sample(&editor, window).ok_or("preview")?.rect;
                    let artwork = board.layout.get(anchor).ok_or("artwork")?;
                    let (x, y) = scene.track_position(board.layout.board).ok_or("position")?;
                    let expected = Rect::new(
                        (x + artwork.x) * 607.0 / width,
                        (y + artwork.y - scene.preview_height()) * 850.0 / height,
                        artwork.w * 607.0 / width,
                        artwork.h * 850.0 / height,
                    );
                    for (actual, expected) in [
                        (preview.x, expected.x),
                        (preview.y, expected.y),
                        (preview.w, expected.w),
                        (preview.h, expected.h),
                    ] {
                        assert!(
                            (actual - expected).abs() < 0.001,
                            "{preview:?} != {expected:?}"
                        );
                    }
                }
            }
        }
        Ok(())
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "The test exercises track placement, layering and visibility"
    )]
    fn previews_render_in_the_shared_behind_board_layer_and_obey_visibility()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut editor = editor()?;
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "glide-track-preview-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(root.join("default"))?;
        let mut skin = Skin::parse(crate::ui::skin::TINY_TRACK_SKIN)?;
        editor
            .document
            .skin
            .track_layouts
            .clone_from(&skin.track_layouts);
        skin.plates.clone_from(&editor.document.skin.plates);
        skin.art.push(ArtDef {
            key: ArtKey::Plate(Board::Main),
            file: "main.png".into(),
            label: false,
        });
        skin.add_id(IdKind::Approach, "a".into(), "a.png".into());
        skin.add_id(IdKind::Altitude, "c".into(), "c.png".into());
        for file in ["main.png", "a.png", "c.png"] {
            std::fs::write(
                root.join("default").join(file),
                super::super::tests::TINY_PNG,
            )?;
        }
        let art = SkinArt::new(skin, &root, &mut Assets::<Image>::default());
        editor.assets = super::super::sizing::catalogue(&art.skin);
        editor.asset_context = art.skin.clone();
        editor.show_all = true;
        editor.zoom = 2.5;
        editor.pan = Vec2::new(17.0, -23.0);
        let render = |editor: &Editor| {
            let mut app = App::new();
            let parent = app.world_mut().spawn_empty().id();
            let mut queue = bevy::ecs::world::CommandQueue::default();
            super::super::draw_canvas(
                &mut Commands::new(&mut queue, app.world()),
                parent,
                editor,
                &art,
            );
            queue.apply(app.world_mut());
            app.add_systems(Update, crate::ui::bevy_ui::board_view::apply_preview_scale);
            app.update();
            app
        };
        let mut app = render(&editor);
        let world = app.world_mut();
        let mut images = world.query::<(&ImageNode, &Node, &ChildOf)>();
        assert_eq!(images.iter(world).count(), 3);
        for window in WINDOWS {
            let sample = sample(&editor, window).ok_or("sample")?;
            let (handle, _) = art.image(sample.asset.art).ok_or("image")?;
            let (_, node, parent) = images
                .iter(world)
                .find(|(image, _, _)| image.image == handle)
                .ok_or("rendered track")?;
            let wrapper = parent.parent();
            let layer = world
                .get::<ChildOf>(wrapper)
                .ok_or("track wrapper")?
                .parent();
            assert_eq!(world.get::<ZIndex>(layer), Some(&ZIndex(-1)));
            assert_eq!(
                world.get::<Node>(layer).ok_or("track layer")?.overflow,
                Overflow::default()
            );
            let placement = world.get::<Node>(wrapper).ok_or("track placement")?;
            assert_eq!(
                placement.left,
                px(editor.pan.x + sample.rect.x * editor.zoom)
            );
            assert_eq!(
                placement.top,
                px(editor.pan.y + sample.rect.y * editor.zoom)
            );
            assert_eq!(node.left, px(0));
            assert_eq!(node.top, px(0));
            assert_eq!(node.width, px(sample.rect.w * editor.zoom));
            assert_eq!(node.height, px(sample.rect.h * editor.zoom));
        }
        editor.viewport = Vec2::new(900.0, 600.0);
        editor.fit();
        for window in WINDOWS {
            let rect = sample(&editor, window).ok_or("fitted preview")?.rect;
            let start = editor.pan + Vec2::new(rect.x, rect.y) * editor.zoom;
            let end = start + Vec2::new(rect.w, rect.h) * editor.zoom;
            assert!(start.cmpge(Vec2::ZERO).all());
            assert!(end.cmple(editor.viewport).all());
        }
        editor.show_all = false;
        let mut app = render(&editor);
        let world = app.world_mut();
        assert_eq!(world.query::<&ImageNode>().iter(world).count(), 2);
        editor.samples = false;
        let mut app = render(&editor);
        let world = app.world_mut();
        assert_eq!(world.query::<&ImageNode>().iter(world).count(), 1);
        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}
