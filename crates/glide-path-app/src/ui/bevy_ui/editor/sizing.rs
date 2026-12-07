//! True-size asset comparison; comparison transforms never affect gameplay.

use std::path::Path;

use bevy::prelude::*;

use super::{
    ACCENT, Action, Chrome, Drag, Drawing, ERROR_COLOR, Editor, FOOT, Field, InspectorBody, LEFT,
    PAGE, PANEL, Properties, RIGHT, SkinArt, TOP, ValidationMessage, button, checkbox, cycle,
    field_value, placed, property_field, row, text, wrap_rotation,
};
use crate::ui::art::{ArtKey, Board};
use crate::ui::layout::Rect;
use crate::ui::skin::{ComponentKind, Skin, WorkspaceItem};

#[derive(Debug, Clone)]
pub(super) struct Asset {
    pub(super) file: String,
    pub(super) art: ArtKey,
    pub(super) kind: ComponentKind,
}

pub(super) fn catalogue(skin: &Skin) -> Vec<Asset> {
    let mut assets: Vec<_> = skin
        .art
        .iter()
        .filter_map(|asset| {
            ComponentKind::of(asset.key).map(|kind| Asset {
                file: asset.file.clone(),
                art: asset.key,
                kind,
            })
        })
        .collect();
    assets.sort_by(|a, b| a.kind.label().cmp(b.kind.label()).then(a.file.cmp(&b.file)));
    assets.dedup_by(|a, b| a.file == b.file);
    assets
}

fn asset_for<'a>(editor: &'a Editor, item: &WorkspaceItem) -> Option<&'a Asset> {
    editor.assets.iter().find(|asset| asset.file == item.file)
}

fn item_rect(editor: &Editor, item: &WorkspaceItem) -> Option<Rect> {
    let asset = asset_for(editor, item)?;
    Some(editor.document.skin.preview_rect(
        &editor.asset_context,
        asset.art,
        Rect::new(item.center.0, item.center.1, 0.0, 0.0),
    ))
}

pub(super) fn properties(editor: &Editor) -> Option<Properties> {
    let item = editor
        .document
        .skin
        .workspace
        .get(editor.workspace_selected?)?;
    Some(Properties {
        bounds: item_rect(editor, item)?,
        angle: Some(item.angle),
        pivot: None,
        step: None,
    })
}

pub(super) fn bounds(editor: &Editor) -> Rect {
    let (w, h) = editor.document.skin.board_size(Board::Main);
    editor
        .document
        .skin
        .workspace
        .iter()
        .filter_map(|item| item_rect(editor, item).map(|rect| rect.turned(item.angle, None)))
        .fold(Rect::new(0.0, 0.0, w, h), Rect::union)
}

pub(super) fn family_count(editor: &Editor) -> usize {
    editor
        .assets
        .iter()
        .filter(|asset| asset.kind == editor.component)
        .count()
}

fn track(kind: ComponentKind) -> bool {
    matches!(
        kind,
        ComponentKind::ApproachTrack | ComponentKind::AltitudeTrack
    )
}

fn fixed_reference(kind: ComponentKind) -> bool {
    kind == ComponentKind::Board(Board::Main)
}

pub(super) fn chrome(commands: &mut Commands, editor: &Editor) {
    commands
        .spawn((
            Chrome,
            Node {
                position_type: PositionType::Absolute,
                left: px(12),
                top: px(TOP),
                width: px(LEFT - 24.0),
                flex_direction: FlexDirection::Column,
                row_gap: px(5),
                padding: UiRect::all(px(8)),
                ..default()
            },
            BackgroundColor(PANEL),
        ))
        .with_children(|palette| {
            palette.spawn(text("Component Sizes", 18.0));
            palette.spawn(text(editor.component.label(), 16.0));
            palette.spawn(row()).with_children(|r| {
                r.spawn(button(Action::Family(-1), "Previous type"));
                r.spawn(button(Action::Family(1), "Next type"));
            });
            palette.spawn(text("Click an asset to add a comparison", 12.0));
            let family: Vec<_> = editor
                .assets
                .iter()
                .enumerate()
                .filter(|(_, asset)| asset.kind == editor.component)
                .collect();
            if family.is_empty() {
                palette.spawn(text("No loaded images for this type.", 14.0));
            }
            for (index, asset) in family.iter().skip(editor.page * PAGE).take(PAGE) {
                let name = Path::new(&asset.file)
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .unwrap_or(&asset.file);
                palette.spawn(button(Action::Asset(*index), format!("Add: {name}")));
            }
            palette.spawn(row()).with_children(|r| {
                r.spawn(button(Action::Page(-1), "Previous"));
                r.spawn(button(Action::Page(1), "Next"));
                r.spawn(text(
                    format!("{}/{}", editor.page + 1, family.len().div_ceil(PAGE).max(1)),
                    13.0,
                ));
            });
        });
    commands
        .spawn((
            Chrome,
            Node {
                position_type: PositionType::Absolute,
                right: px(12),
                top: px(TOP),
                bottom: px(FOOT),
                width: px(RIGHT - 24.0),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(PANEL),
        ))
        .with_children(|panel| {
            panel
                .spawn((
                    InspectorBody,
                    Node {
                        width: percent(100),
                        padding: UiRect::all(px(8)),
                        row_gap: px(5),
                        flex_direction: FlexDirection::Column,
                        ..default()
                    },
                    UiTransform::from_translation(Val2::px(0.0, -editor.inspector_scroll)),
                ))
                .with_children(|inspector| controls(inspector, editor));
        });
}

fn controls(panel: &mut ChildSpawnerCommands, editor: &Editor) {
    panel.spawn(text("Shared size in main-board units", 16.0));
    let editable = !fixed_reference(editor.component);
    property_field(panel, editor, Field::SizeWidth, "Width", editable);
    property_field(
        panel,
        editor,
        Field::SizeHeight,
        if track(editor.component) {
            "Row pitch"
        } else {
            "Height"
        },
        editable,
    );
    if editable {
        if !track(editor.component) {
            panel.spawn(checkbox(
                Action::Aspect,
                "Lock aspect ratio",
                editor.aspect_locked,
            ));
        }
        panel.spawn(button(Action::SizeApply, "Apply shared size"));
    } else {
        panel.spawn(text("Main board: locked reference ruler.", 13.0));
    }
    if let Some(item) = editor
        .workspace_selected
        .and_then(|index| editor.document.skin.workspace.get(index))
    {
        panel.spawn(text(format!("Comparison: {}", item.file), 13.0));
        for (field, label) in [
            (Field::X, "Centre X"),
            (Field::Y, "Centre Y"),
            (Field::Angle, "Angle (CW)"),
        ] {
            property_field(panel, editor, field, label, true);
        }
        panel.spawn(button(Action::Apply, "Apply comparison position"));
        panel.spawn(row()).with_children(|r| {
            r.spawn(button(Action::Order(-1), "Backward"));
            r.spawn(button(Action::Order(1), "Forward"));
        });
        panel.spawn(row()).with_children(|r| {
            r.spawn(button(Action::Order(-2), "Send to back"));
            r.spawn(button(Action::Order(2), "Bring to front"));
        });
        panel.spawn(button(Action::Remove, "Remove comparison"));
    }
    panel
        .spawn((ValidationMessage, text("", 12.0)))
        .insert(TextColor(ERROR_COLOR));
    panel.spawn(text(
        "Main board is the ruler, not the current zoom.\nSizes affect every use in gameplay.\nComparison positions and layers affect this canvas only.\n\nDrag: move; bottom-right: resize shared size\nTop-left R handle / Q/E: rotate comparison\nArrows: move; Ctrl+arrows: resize\nShift: 10 steps; hold keys to repeat\nEnter: apply; Ctrl+Z/Y: undo/redo\nWheel: zoom; middle drag: pan\nCtrl+S: save sizes and workspace",
        12.0,
    ));
}

pub(super) fn draw(commands: &mut Commands, parent: Entity, editor: &Editor, art: &SkinArt) {
    commands.entity(parent).with_children(|canvas| {
        canvas
            .spawn((
                Drawing,
                Node {
                    width: percent(100),
                    height: percent(100),
                    ..default()
                },
            ))
            .with_children(|drawing| {
                let (w, h) = editor.document.skin.board_size(Board::Main);
                let node = placed(editor.pan.x, editor.pan.y, w * editor.zoom, h * editor.zoom);
                if let Some((image, _)) = art.image(ArtKey::Plate(Board::Main)) {
                    drawing.spawn((node, ImageNode::new(image)));
                } else {
                    drawing.spawn((
                        node,
                        BackgroundColor(PANEL),
                        children![text("Main board reference", 18.0)],
                    ));
                }
                for item in &editor.document.skin.workspace {
                    if let Some(asset) = asset_for(editor, item)
                        && let Some(bounds) = item_rect(editor, item)
                        && let Some((image, _)) = art.image(asset.art)
                    {
                        drawing.spawn((
                            screen_rect(editor, bounds),
                            ImageNode::new(image),
                            super::super::animate::resting(item.angle, Vec2::ZERO),
                        ));
                    } else {
                        let position =
                            editor.pan + Vec2::new(item.center.0, item.center.1) * editor.zoom;
                        drawing
                            .spawn((
                                placed(position.x, position.y, 240.0, 36.0),
                                text(format!("Missing comparison image: {}", item.file), 12.0),
                            ))
                            .insert(TextColor(ERROR_COLOR));
                    }
                }
                if let Some(p) = properties(editor) {
                    let mut node = screen_rect(editor, p.bounds);
                    node.border = UiRect::all(px(2));
                    drawing.spawn((node, BorderColor::all(ACCENT)));
                    let corner = editor.pan
                        + Vec2::new(p.bounds.x + p.bounds.w, p.bounds.y + p.bounds.h) * editor.zoom;
                    drawing.spawn((
                        placed(corner.x - 5.0, corner.y - 5.0, 10.0, 10.0),
                        BackgroundColor(ACCENT),
                    ));
                    let position = editor.pan + Vec2::new(p.bounds.x, p.bounds.y) * editor.zoom;
                    drawing.spawn((
                        placed(position.x - 22.0, position.y - 22.0, 18.0, 18.0),
                        BackgroundColor(ACCENT),
                        children![text("R", 12.0)],
                    ));
                }
            });
    });
}

fn screen_rect(editor: &Editor, rect: Rect) -> Node {
    let position = editor.pan + Vec2::new(rect.x, rect.y) * editor.zoom;
    placed(
        position.x,
        position.y,
        rect.w * editor.zoom,
        rect.h * editor.zoom,
    )
}

pub(super) fn pick(editor: &mut Editor, point: Vec2) {
    let picked = editor
        .document
        .skin
        .workspace
        .iter()
        .enumerate()
        .rev()
        .find_map(|(index, item)| {
            let rect = item_rect(editor, item)?;
            let center = Vec2::new(item.center.0, item.center.1);
            let point = Rot2::degrees(-item.angle) * (point - center);
            (point.x.abs() <= rect.w / 2.0 && point.y.abs() <= rect.h / 2.0).then_some(index)
        });
    editor.workspace_selected = picked;
    if let Some(index) = picked
        && let Some(item) = editor.document.skin.workspace.get(index)
        && let Some(asset) = asset_for(editor, item)
    {
        editor.component = asset.kind;
        editor.page = 0;
        editor.document.begin_gesture();
        if let Some(p) = properties(editor) {
            editor.drag = Some(Drag::Move {
                start: point,
                properties: p,
            });
        }
    }
    editor.refresh();
}

pub(super) fn change(editor: &mut Editor, p: Properties) {
    editor.message = match set_properties(editor, p) {
        Ok(()) => "Edited comparison; shared sizes apply everywhere.".to_owned(),
        Err(error) => format!("Not applied: {error}"),
    };
    editor.canvas_dirty = true;
}

pub(super) fn set_properties(editor: &mut Editor, p: Properties) -> Result<(), String> {
    let index = editor.workspace_selected.ok_or("Select a comparison")?;
    let before = properties(editor).ok_or("Comparison image is unavailable")?;
    let kind = editor.component;
    let size = editor.document.skin.component_size(kind);
    let dimensions = if track(kind) {
        (
            size.0 * p.bounds.w / before.bounds.w,
            size.1 * p.bounds.h / before.bounds.h,
        )
    } else {
        (p.bounds.w, p.bounds.h)
    };
    let dimensions = constrained_size(editor, dimensions, size);
    let resized = p.bounds.w.total_cmp(&before.bounds.w).is_ne()
        || p.bounds.h.total_cmp(&before.bounds.h).is_ne();
    editor.document.edit(|skin| {
        if dimensions != size {
            if let Some((_, current)) = skin.component_sizes.iter_mut().find(|(k, _)| *k == kind) {
                *current = dimensions;
            } else {
                skin.component_sizes.push((kind, dimensions));
            }
        }
        if let Some(item) = skin.workspace.get_mut(index) {
            if !resized {
                item.center = (p.bounds.x + p.bounds.w / 2.0, p.bounds.y + p.bounds.h / 2.0);
            }
            item.angle = wrap_rotation(p.angle.unwrap_or(0.0));
        }
    })
}

fn constrained_size(editor: &Editor, size: (f32, f32), before: (f32, f32)) -> (f32, f32) {
    if size == before {
        return before;
    }
    if editor.aspect_locked && !track(editor.component) {
        if size.0.total_cmp(&before.0).is_ne() {
            return (size.0, size.0 * before.1 / before.0);
        }
        return (size.1 * before.0 / before.1, size.1);
    }
    size
}

pub(super) fn apply(editor: &mut Editor, values: &[(Field, String)]) {
    let result = (|| {
        let width = field_value(editor, values, Field::SizeWidth)?;
        let height = field_value(editor, values, Field::SizeHeight)?;
        let before = editor.document.skin.component_size(editor.component);
        let (w, h) = constrained_size(editor, (width, height), before);
        editor.document.component_size(editor.component, w, h)
    })();
    editor.message = match result {
        Ok(()) => "Applied shared component size; placements are unchanged.".to_owned(),
        Err(error) => format!("Not applied: {error}; restored shared size."),
    };
}

pub(super) fn activate(editor: &mut Editor, action: Action) {
    let result = match action {
        Action::Family(direction) => {
            let families: Vec<_> = ComponentKind::ALL
                .into_iter()
                .filter(|kind| editor.assets.iter().any(|asset| asset.kind == *kind))
                .collect();
            if let Some(index) = families.iter().position(|kind| *kind == editor.component) {
                if let Some(kind) = families.get(cycle(index, families.len(), direction)) {
                    editor.component = *kind;
                }
            } else if let Some(kind) = families.first() {
                editor.component = *kind;
            }
            editor.workspace_selected = None;
            editor.page = 0;
            editor.selection_changed();
            Ok(())
        }
        Action::Asset(index) => add(editor, index),
        Action::Remove => remove(editor),
        Action::Order(direction) => reorder(editor, direction),
        Action::Aspect => {
            editor.aspect_locked = !editor.aspect_locked;
            Ok(())
        }
        _ => return,
    };
    if let Err(error) = result {
        editor.message = error;
    }
}

pub(super) fn sync_selection(editor: &mut Editor) {
    if let Some(index) = editor.workspace_selected {
        if let Some(item) = editor.document.skin.workspace.get(index) {
            if let Some(asset) = asset_for(editor, item) {
                editor.component = asset.kind;
            }
        } else {
            editor.workspace_selected = None;
        }
    }
}

fn add(editor: &mut Editor, index: usize) -> Result<(), String> {
    let asset = editor.assets.get(index).ok_or("Missing asset")?;
    if fixed_reference(asset.kind) {
        "Main board is the locked reference.".clone_into(&mut editor.message);
        editor.workspace_selected = None;
        return Ok(());
    }
    let point = (editor.viewport / 2.0 - editor.pan) / editor.zoom;
    let item = WorkspaceItem {
        file: asset.file.clone(),
        center: (editor.snap(point.x), editor.snap(point.y)),
        angle: 0.0,
    };
    let index = editor.document.skin.workspace.len();
    editor.document.edit(|skin| skin.workspace.push(item))?;
    editor.workspace_selected = Some(index);
    Ok(())
}

fn remove(editor: &mut Editor) -> Result<(), String> {
    let index = editor
        .workspace_selected
        .ok_or("Select a comparison to remove")?;
    if index >= editor.document.skin.workspace.len() {
        return Err("Comparison no longer exists".into());
    }
    editor.document.edit(|skin| {
        skin.workspace.remove(index);
    })?;
    editor.workspace_selected = None;
    Ok(())
}

fn reorder(editor: &mut Editor, direction: i32) -> Result<(), String> {
    let index = editor
        .workspace_selected
        .ok_or("Select a comparison to reorder")?;
    let last = editor
        .document
        .skin
        .workspace
        .len()
        .checked_sub(1)
        .ok_or("Empty workspace")?;
    if index > last {
        return Err("Comparison no longer exists".into());
    }
    let destination = match direction {
        -2 => 0,
        -1 => index.saturating_sub(1),
        1 => (index + 1).min(last),
        _ => last,
    };
    editor.document.edit(|skin| {
        let item = skin.workspace.remove(index);
        skin.workspace.insert(destination, item);
    })?;
    editor.workspace_selected = Some(destination);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::skin::editor::Document;

    fn editor() -> Result<Editor, String> {
        let document = Document::open(Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/board-geometry.ron"
        )))?;
        let mut editor = Editor::new(document, String::new());
        editor.asset_context = editor.document.skin.clone();
        editor.sizing_screen = true;
        editor.zoom = 2.0;
        editor.pan = Vec2::new(30.0, 40.0);
        editor.viewport = Vec2::new(800.0, 700.0);
        editor.assets = vec![
            Asset {
                file: "pieces/tokens/trainee_1.png".into(),
                art: ArtKey::TraineeToken(1),
                kind: ComponentKind::Trainee,
            },
            Asset {
                file: "pieces/tokens/trainee_2.png".into(),
                art: ArtKey::TraineeToken(2),
                kind: ComponentKind::Trainee,
            },
        ];
        Ok(editor)
    }

    #[test]
    fn comparisons_can_be_reselected_after_deselecting_changing_family_and_removing()
    -> Result<(), String> {
        let mut editor = editor()?;
        add(&mut editor, 0)?;
        let point = editor.document.skin.workspace.first().ok_or("item")?.center;
        let local = editor.pan + Vec2::new(point.0, point.1) * editor.zoom;
        let blank = editor.pan - Vec2::splat(1000.0) * editor.zoom;
        super::super::start_drag(&mut editor, blank);
        assert_eq!(editor.workspace_selected, None);
        super::super::start_drag(&mut editor, local);
        assert_eq!(editor.workspace_selected, Some(0));
        editor.document.finish_gesture();
        editor.drag = None;
        activate(&mut editor, Action::Family(1));
        assert_eq!(editor.workspace_selected, None);
        super::super::start_drag(&mut editor, local);
        assert_eq!(editor.workspace_selected, Some(0));
        editor.document.finish_gesture();
        editor.drag = None;
        remove(&mut editor)?;
        assert_eq!(editor.document.skin.workspace, []);
        editor.document.undo();
        super::super::start_drag(&mut editor, local);
        assert_eq!(editor.workspace_selected, Some(0));
        Ok(())
    }

    #[test]
    fn module_comparisons_have_visible_sizes_and_resizing_keeps_board_previews_consistent()
    -> Result<(), String> {
        let mut editor = editor()?;
        let plates = editor.document.skin.plates.clone();
        for board in [Board::Trainee, Board::Wind] {
            let kind = ComponentKind::Board(board);
            let asset = Asset {
                file: format!("boards/{board:?}.png"),
                art: ArtKey::Plate(board),
                kind,
            };
            editor.assets.push(asset);
            editor.component = kind;
            let before = editor.document.skin.board_size(board);
            let index = editor.assets.len() - 1;
            add(&mut editor, index)?;
            let p = properties(&editor).ok_or("module comparison")?;
            assert_eq!((p.bounds.w, p.bounds.h), before);
            let corner = editor.pan
                + Vec2::new(p.bounds.x + p.bounds.w, p.bounds.y + p.bounds.h) * editor.zoom;
            super::super::start_drag(&mut editor, corner);
            let drag = editor.drag.ok_or("resize gesture")?;
            assert!(matches!(drag, Drag::Resize { .. }));
            let delta = Vec2::new(10.0 * editor.zoom, 0.0);
            super::super::drag_to(&mut editor, drag, corner + delta);
            editor.document.finish_gesture();
            editor.drag = None;
            let changed = editor.document.skin.board_size(board);
            assert!((changed.0 - before.0 - 10.0).abs() < 0.001);
            assert!((changed.1 - before.1 * changed.0 / before.0).abs() < 0.001);
            editor.document.undo();
            let mut resized = p;
            resized.bounds.w *= 2.0;
            set_properties(&mut editor, resized)?;
            let after = properties(&editor).ok_or("resized module")?.bounds;
            assert_eq!((after.w, after.h), (before.0 * 2.0, before.1 * 2.0));
            let (index, plate) = editor
                .document
                .skin
                .plates
                .iter()
                .enumerate()
                .find(|(_, plate)| plate.board == board)
                .ok_or("plate")?;
            let target = super::super::targets(plate)
                .into_iter()
                .next()
                .ok_or("target")?;
            let art = target.art(plate).ok_or("piece")?;
            let expected = editor
                .document
                .skin
                .component_size(ComponentKind::of(art).ok_or("kind")?);
            let piece = editor
                .document
                .properties(index, target)
                .ok_or("piece bounds")?
                .bounds;
            assert!((piece.w * after.w / plate.width - expected.0).abs() < 0.001);
            assert!((piece.h * after.h / plate.height - expected.1).abs() < 0.001);
            assert_eq!(editor.document.skin.plates, plates);
        }
        Ok(())
    }

    #[test]
    fn comparison_order_picks_the_frontmost_and_never_changes_gameplay_geometry()
    -> Result<(), String> {
        let mut editor = editor()?;
        add(&mut editor, 0)?;
        add(&mut editor, 1)?;
        let plates = editor.document.skin.plates.clone();
        let sizes = editor.document.skin.component_sizes.clone();
        let point = editor.document.skin.workspace.first().ok_or("item")?.center;
        pick(&mut editor, Vec2::new(point.0, point.1));
        assert_eq!(editor.workspace_selected, Some(1));
        editor.document.finish_gesture();
        editor.drag = None;
        reorder(&mut editor, -2)?;
        assert_eq!(editor.workspace_selected, Some(0));
        assert_eq!(
            editor.document.skin.workspace.first().ok_or("item")?.file,
            "pieces/tokens/trainee_2.png"
        );
        pick(&mut editor, Vec2::new(point.0, point.1));
        assert_eq!(editor.workspace_selected, Some(1));
        assert_eq!(editor.document.skin.plates, plates);
        assert_eq!(editor.document.skin.component_sizes, sizes);
        let roundtrip = Skin::parse(&editor.document.text()?)?;
        assert_eq!(roundtrip.workspace, editor.document.skin.workspace);
        editor.document.undo();
        assert_eq!(
            editor.document.skin.workspace.first().ok_or("item")?.file,
            "pieces/tokens/trainee_1.png"
        );
        Ok(())
    }

    #[test]
    fn resizing_one_comparison_updates_both_faces_without_moving_their_centres()
    -> Result<(), String> {
        let mut editor = editor()?;
        editor.aspect_locked = false;
        add(&mut editor, 0)?;
        add(&mut editor, 1)?;
        let positions = editor.document.skin.workspace.clone();
        let plates = editor.document.skin.plates.clone();
        let mut p = properties(&editor).ok_or("properties")?;
        p.bounds.w = 85.0;
        p.bounds.h = 86.0;
        set_properties(&mut editor, p)?;
        assert_eq!(
            editor.document.skin.component_size(ComponentKind::Trainee),
            (85.0, 86.0)
        );
        assert_eq!(editor.document.skin.workspace, positions);
        assert_eq!(editor.document.skin.plates, plates);
        for item in &editor.document.skin.workspace {
            let rect = item_rect(&editor, item).ok_or("rect")?;
            assert_eq!((rect.w, rect.h), (85.0, 86.0));
        }
        assert_eq!(editor.zoom, 2.0);
        assert_eq!(editor.pan, Vec2::new(30.0, 40.0));
        Ok(())
    }

    #[test]
    fn comparison_positions_allow_negative_overflow_and_remain_undoable() -> Result<(), String> {
        let mut editor = editor()?;
        editor
            .document
            .component_size(ComponentKind::Trainee, 85.3, 87.7)?;
        add(&mut editor, 0)?;
        let before = editor.document.skin.workspace.clone();
        let sizes = editor.document.skin.component_sizes.clone();
        let mut p = properties(&editor).ok_or("properties")?;
        p.bounds.x = -1000.0;
        p.bounds.y = -2000.0;
        set_properties(&mut editor, p)?;
        let drawn = properties(&editor).ok_or("properties")?.bounds;
        assert_eq!((drawn.x, drawn.y), (-1000.0, -2000.0));
        assert_eq!(editor.document.skin.component_sizes, sizes);
        let fitted = bounds(&editor);
        assert!(fitted.x <= drawn.x && fitted.y <= drawn.y);
        editor.document.undo();
        assert_eq!(editor.document.skin.workspace, before);
        Ok(())
    }
}
