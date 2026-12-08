//! A pixel ruler for the first playable row; calibration never resizes artwork.

use bevy::prelude::*;

use super::sizing::Asset;
use super::{
    ACCENT, Action, Chrome, Drag, Drawing, ERROR_COLOR, Editor, FOOT, Field, InspectorBody, LEFT,
    PANEL, Properties, RIGHT, SkinArt, TOP, ValidationMessage, artwork, button, checkbox,
    field_value, placed, property_field, row, text, text_box, tracks,
};
use crate::ui::art::{Anchor, ArtKey};
use crate::ui::layout::{Rect, traffic_grid};
use crate::ui::skin::TrackImage;
use crate::ui::skin::track::{Content, Kind, PrintedProfile, PrintedStep, TrackDef};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Part {
    Row,
    Traffic,
    Retry,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Command {
    Kind,
    Part(Part),
    Traffic(i32),
    Penguins,
    Profile,
    FitTrack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Dimension {
    X,
    Bottom,
    Height,
}

#[derive(Debug)]
pub(super) struct State {
    pub(super) kind: Kind,
    part: Part,
    traffic: u8,
    pub(super) penguins: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            kind: Kind::Approach,
            part: Part::Row,
            traffic: 4,
            penguins: false,
        }
    }
}

pub(super) fn open(editor: &mut Editor, window: Option<Anchor>) {
    if let Some(window) = window {
        editor.calibration.kind = if window == Anchor::DescentWindow {
            Kind::Altitude
        } else {
            Kind::Approach
        };
    }
    editor.calibration.part = Part::Row;
    editor.calibration_screen = true;
    editor.sizing_screen = false;
    editor.selection_changed();
    editor.fit();
}

#[derive(Component)]
pub(super) struct ProfileInput;

pub(super) fn window(editor: &Editor) -> Anchor {
    match editor.calibration.kind {
        Kind::Approach => Anchor::ApproachWindow,
        Kind::Altitude => Anchor::DescentWindow,
    }
}

fn asset(editor: &Editor) -> Option<&Asset> {
    tracks::selected_asset(editor, window(editor))
}

fn id(editor: &Editor, asset: &Asset) -> Option<String> {
    let (ArtKey::ApproachTrack(index) | ArtKey::AltitudeTrack(index)) = asset.art else {
        return None;
    };
    editor
        .asset_context
        .ids
        .get(index)
        .map(|(_, id)| id.clone())
}

pub(super) fn definition(editor: &Editor, asset: &Asset) -> Result<TrackDef, String> {
    let kind = asset.kind.track().ok_or("Not a track")?;
    if let Some(def) = editor
        .document
        .skin
        .track_layouts
        .iter()
        .find(|def| def.kind() == kind)
    {
        Ok(def.clone())
    } else if let Some(track) = editor.asset_context.track_image(asset.art) {
        Ok(track.definition().clone())
    } else {
        TrackDef::standard(kind)
    }
}

pub(super) fn geometry(editor: &Editor, asset: &Asset) -> Result<TrackImage, String> {
    let def = definition(editor, asset)?;
    let (width, height) = image_dimensions(editor, asset)?;
    def.image_size(width, height)?
        .with_profile(&id(editor, asset).ok_or("Missing track ID")?)
}

fn image_dimensions(editor: &Editor, asset: &Asset) -> Result<(f32, f32), String> {
    if let Some((_, size)) = editor
        .asset_context
        .raw_track_sizes
        .iter()
        .find(|(key, _)| *key == asset.art)
    {
        return Ok(*size);
    }
    let original = editor
        .asset_context
        .track_image(asset.art)
        .ok_or("Missing image dimensions")?;
    Ok((
        original.family_size().0,
        original.image_height().ok_or("Missing track height")?,
    ))
}

fn current(editor: &Editor) -> Option<TrackDef> {
    definition(editor, asset(editor)?).ok()
}

fn origin(editor: &Editor, def: &TrackDef) -> Option<Vec2> {
    let (_, height) = image_dimensions(editor, asset(editor)?).ok()?;
    Some(Vec2::new(
        def.row.x,
        height - def.row.bottom - def.row.height,
    ))
}

pub(super) fn value(editor: &Editor, dimension: Dimension) -> Option<f32> {
    let def = current(editor)?;
    Some(match dimension {
        Dimension::X => def.row.x,
        Dimension::Bottom => def.row.bottom,
        Dimension::Height => def.row.height,
    })
}

pub(super) fn local_value(editor: &Editor, field: Field) -> Option<f32> {
    let def = current(editor)?;
    match (editor.calibration.part, def.content) {
        (
            Part::Traffic,
            Content::Approach {
                traffic: (traffic_x, traffic_y, traffic_width, traffic_height),
            },
        ) => match field {
            Field::X => Some(traffic_x),
            Field::Y => Some(traffic_y),
            Field::Width => Some(traffic_width),
            Field::Height => Some(traffic_height),
            _ => None,
        },
        (
            Part::Retry,
            Content::Altitude {
                retry: (retry_x, retry_y),
                ..
            },
        ) => match field {
            Field::X => Some(retry_x),
            Field::Y => Some(retry_y),
            _ => None,
        },
        _ => None,
    }
}

pub(super) fn properties(editor: &Editor) -> Option<Properties> {
    let def = current(editor)?;
    let origin = origin(editor, &def)?;
    let bounds = match (editor.calibration.part, &def.content) {
        (Part::Row, _) => Rect::new(origin.x, origin.y, 1.0, def.row.height),
        (
            Part::Traffic,
            Content::Approach {
                traffic: (traffic_x, traffic_y, traffic_width, traffic_height),
            },
        ) => Rect::new(
            origin.x + traffic_x,
            origin.y + traffic_y,
            *traffic_width,
            *traffic_height,
        ),
        (
            Part::Retry,
            Content::Altitude {
                retry: (retry_x, retry_y),
                ..
            },
        ) => Rect::new(origin.x + retry_x - 0.5, origin.y + retry_y - 0.5, 1.0, 1.0),
        _ => return None,
    };
    Some(Properties {
        bounds,
        angle: None,
        step: None,
    })
}

pub(super) fn is_area(editor: &Editor) -> bool {
    editor.calibration.part == Part::Traffic
}

fn store(editor: &mut Editor, def: TrackDef) -> Result<(), String> {
    editor.document.edit(|skin| {
        skin.track_layouts
            .retain(|other| other.kind() != def.kind());
        skin.track_layouts.push(def);
    })
}

pub(super) fn change(editor: &mut Editor, p: Properties) -> Result<(), String> {
    let mut def = current(editor).ok_or("Select a track first")?;
    let origin = origin(editor, &def).ok_or("Missing track dimensions")?;
    let b = p.bounds;
    match (editor.calibration.part, &mut def.content) {
        (Part::Row, _) => {
            let (_, height) =
                image_dimensions(editor, asset(editor).ok_or("Select a track first")?)?;
            def.row.x = b.x;
            def.row.height = b.h;
            def.row.bottom = height - b.y - b.h;
        }
        (Part::Traffic, Content::Approach { traffic }) => {
            *traffic = (b.x - origin.x, b.y - origin.y, b.w, b.h);
        }
        (Part::Retry, Content::Altitude { retry, .. }) => {
            *retry = (b.x + b.w / 2.0 - origin.x, b.y + b.h / 2.0 - origin.y);
        }
        _ => return Err("Attachment does not belong to this track family".into()),
    }
    store(editor, def)
}

pub(super) fn edited(editor: &Editor, values: &[(Field, String)]) -> Result<TrackDef, String> {
    let mut def = current(editor).ok_or("Select a track first")?;
    def.row.x = field_value(editor, values, Field::Calibration(Dimension::X))?;
    def.row.bottom = field_value(editor, values, Field::Calibration(Dimension::Bottom))?;
    def.row.height = field_value(editor, values, Field::Calibration(Dimension::Height))?;
    if editor.calibration.part != Part::Row {
        let x = field_value(editor, values, Field::X)?;
        let y = field_value(editor, values, Field::Y)?;
        match &mut def.content {
            Content::Approach { traffic } => {
                *traffic = (
                    x,
                    y,
                    field_value(editor, values, Field::Width)?,
                    field_value(editor, values, Field::Height)?,
                );
            }
            Content::Altitude { retry, .. } => *retry = (x, y),
        }
    }
    def.check()?;
    Ok(def)
}

pub(super) fn apply(editor: &mut Editor, values: &[(Field, String)]) -> Result<(), String> {
    let def = edited(editor, values)?;
    store(editor, def)
}

pub(super) fn activate(
    editor: &mut Editor,
    command: Command,
    profile: Option<&str>,
) -> Result<(), String> {
    match command {
        Command::Kind => {
            editor.calibration.kind = match editor.calibration.kind {
                Kind::Approach => Kind::Altitude,
                Kind::Altitude => Kind::Approach,
            };
            editor.calibration.part = Part::Row;
            editor.selection_changed();
            editor.fit();
        }
        Command::Part(part) => {
            editor.calibration.part = part;
            editor.selection_changed();
        }
        Command::Traffic(direction) => {
            editor.calibration.traffic = if direction < 0 {
                editor.calibration.traffic.saturating_sub(1)
            } else {
                editor.calibration.traffic.saturating_add(1)
            };
        }
        Command::Penguins => editor.calibration.penguins = !editor.calibration.penguins,
        Command::Profile => {
            let asset = asset(editor).ok_or("Select a track first")?;
            let id = id(editor, asset).ok_or("Missing track ID")?;
            let mut def = current(editor).ok_or("Select a track first")?;
            let Content::Altitude { profiles, .. } = &mut def.content else {
                return Err("Only altitude tracks have a printed profile".into());
            };
            let steps: Vec<PrintedStep> =
                ron::from_str(profile.ok_or("Missing printed profile input")?)
                    .map_err(|error| format!("Invalid printed profile: {error}"))?;
            profiles.retain(|profile| profile.id != id);
            if !steps.is_empty() {
                profiles.push(PrintedProfile { id, steps });
            }
            store(editor, def)?;
        }
        Command::FitTrack => {
            let asset = asset(editor).ok_or("Select a track first")?;
            let (width, height) = image_dimensions(editor, asset)?;
            let def = definition(editor, asset)?;
            let index = row_index(tracks::space(editor, window(editor)));
            editor.fit_bounds(Rect::new(0.0, index * def.row.height, width, height));
        }
    }
    Ok(())
}

pub(super) fn bounds(editor: &Editor) -> Rect {
    let Some(def) = current(editor) else {
        return Rect::new(0.0, 0.0, 173.0, 96.0);
    };
    let Some(origin) = origin(editor, &def) else {
        return Rect::new(0.0, 0.0, 173.0, 96.0);
    };
    let width = asset(editor)
        .and_then(|asset| image_dimensions(editor, asset).ok())
        .map_or(173.0, |size| size.0);
    token_rects(editor, &def).into_iter().fold(
        Rect::new(origin.x - width / 2.0, origin.y, width, def.row.height),
        Rect::union,
    )
}

pub(super) fn chrome(commands: &mut Commands, editor: &Editor) {
    commands
        .spawn((
            Chrome,
            Node {
                position_type: PositionType::Absolute,
                top: px(TOP),
                left: px(12),
                width: px(LEFT - 24.0),
                flex_direction: FlexDirection::Column,
                row_gap: px(6),
                padding: UiRect::all(px(8)),
                ..default()
            },
            BackgroundColor(PANEL),
        ))
        .with_children(|panel| {
            panel.spawn(text("Track Calibration (image pixels)", 18.0));
            panel.spawn(button(
                Action::Calibration(Command::Kind),
                "Switch approach / altitude",
            ));
            tracks::controls(panel, editor);
            panel.spawn(button(
                Action::Calibration(Command::FitTrack),
                "Fit whole track",
            ));
            panel.spawn(button(
                Action::Calibration(Command::Part(Part::Row)),
                "First-row measuring line",
            ));
            panel.spawn(button(
                Action::Calibration(Command::Part(match editor.calibration.kind {
                    Kind::Approach => Part::Traffic,
                    Kind::Altitude => Part::Retry,
                })),
                match editor.calibration.kind {
                    Kind::Approach => "Traffic region",
                    Kind::Altitude => "Reroll point",
                },
            ));
            panel.spawn(text("Preview samples (not saved)", 15.0));
            if editor.calibration.kind == Kind::Approach {
                panel.spawn(text(
                    format!(
                        "Traffic: {} / capacity {}",
                        editor.calibration.traffic,
                        usize::from(editor.calibration.traffic).div_ceil(4) * 4
                    ),
                    14.0,
                ));
                panel.spawn(row()).with_children(|r| {
                    r.spawn(button(Action::Calibration(Command::Traffic(-1)), "- token"));
                    r.spawn(button(Action::Calibration(Command::Traffic(1)), "+ token"));
                });
                panel.spawn(checkbox(
                    Action::Calibration(Command::Penguins),
                    "Penguins",
                    editor.calibration.penguins,
                ));
                if traffic_overflows(editor) {
                    panel
                        .spawn(text(
                            "Tokens exceed their cells. Enlarge the region or change token size.",
                            13.0,
                        ))
                        .insert(TextColor(ERROR_COLOR));
                }
            }
        });
    commands
        .spawn((
            Chrome,
            Node {
                position_type: PositionType::Absolute,
                top: px(TOP),
                right: px(12),
                width: px(RIGHT - 24.0),
                bottom: px(FOOT),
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
                        flex_direction: FlexDirection::Column,
                        row_gap: px(5),
                        padding: UiRect::all(px(8)),
                        ..default()
                    },
                    UiTransform::from_translation(Val2::px(0.0, -editor.inspector_scroll)),
                ))
                .with_children(|panel| inspector(panel, editor));
        });
}

fn inspector(panel: &mut ChildSpawnerCommands, editor: &Editor) {
    panel.spawn(text("Shared family measurement", 16.0));
    let Some(def) = current(editor) else {
        panel.spawn(text("Load track artwork to edit calibration.", 14.0));
        return;
    };
    for (dimension, label) in [
        (Dimension::X, "Ruler X (image pixels)"),
        (Dimension::Bottom, "Lower end above image bottom"),
        (Dimension::Height, "Row interval (pixels)"),
    ] {
        property_field(panel, editor, Field::Calibration(dimension), label, true);
    }
    if editor.calibration.part != Part::Row {
        panel.spawn(text("Offsets from ruler's upper endpoint", 14.0));
        for (field, label) in [
            (Field::X, "Row X"),
            (Field::Y, "Row Y"),
            (Field::Width, "Width"),
            (Field::Height, "Height"),
        ] {
            if matches!(field, Field::X | Field::Y) || is_area(editor) {
                property_field(panel, editor, field, label, true);
            }
        }
    }
    panel.spawn(button(Action::Apply, "Apply calibration"));
    panel
        .spawn((ValidationMessage, text("", 12.0)))
        .insert(TextColor(ERROR_COLOR));
    if let Some(asset) = asset(editor)
        && let Err(error) = geometry(editor, asset)
    {
        panel
            .spawn(text(error, 13.0))
            .insert(TextColor(ERROR_COLOR));
    }
    if let Content::Altitude { profiles, .. } = &def.content {
        let steps = asset(editor)
            .and_then(|asset| id(editor, asset))
            .and_then(|id| profiles.iter().find(|p| p.id == id))
            .map_or(&[][..], |p| p.steps.as_slice());
        panel.spawn(text(
            "Printed profile for this image (not geometry).\n[] disables compatibility checks.",
            13.0,
        ));
        match ron::ser::to_string(steps) {
            Ok(value) => {
                panel
                    .spawn((
                        text_box(value, bevy::text::TextReadWriteMode::Editable),
                        ProfileInput,
                    ))
                    .insert((
                        Node {
                            min_height: px(80),
                            width: percent(100),
                            padding: UiRect::all(px(5)),
                            ..default()
                        },
                        TextFont::from_font_size(13.0),
                    ));
                panel.spawn(button(
                    Action::Calibration(Command::Profile),
                    "Apply printed profile",
                ));
            }
            Err(error) => {
                panel
                    .spawn(text(format!("Cannot display profile: {error}"), 13.0))
                    .insert(TextColor(ERROR_COLOR));
            }
        }
    }
    panel.spawn(text("Drag the line to place the first (bottommost) row.\nDrag either endpoint to measure one row interval.\nStep buttons slide the image past the fixed ruler.\nTraffic/reroll offsets follow the ruler.\nArtwork aspect ratio never changes.", 12.0));
}

pub(super) fn token(editor: &Editor) -> ArtKey {
    token_for(editor, editor.calibration.kind)
}

pub(super) fn token_for(editor: &Editor, kind: Kind) -> ArtKey {
    match kind {
        Kind::Altitude => ArtKey::Retry,
        Kind::Approach if editor.calibration.penguins => ArtKey::Penguin,
        Kind::Approach => ArtKey::Traffic,
    }
}

pub(super) fn token_rects(editor: &Editor, def: &TrackDef) -> Vec<Rect> {
    let Some(asset) = asset(editor) else {
        return Vec::new();
    };
    let Ok((width, _)) = image_dimensions(editor, asset) else {
        return Vec::new();
    };
    let Some(origin) = origin(editor, def) else {
        return Vec::new();
    };
    rects(editor, def, width, origin)
}

pub(super) fn row_tokens(editor: &Editor, track: &TrackImage) -> Vec<Rect> {
    let def = track.definition();
    rects(
        editor,
        def,
        track.family_size().0,
        Vec2::new(def.row.x, 0.0),
    )
}

fn rects(editor: &Editor, def: &TrackDef, width: f32, origin: Vec2) -> Vec<Rect> {
    let key = token_for(editor, def.kind());
    let rect = editor
        .document
        .skin
        .component_rect(key, Rect::new(0.0, 0.0, 12.0, 12.0));
    let scale = width / editor.document.skin.track_width(def.kind(), width);
    let (token_width, token_height) = (rect.w * scale, rect.h * scale);
    match def.content {
        Content::Approach {
            traffic: (region_x, region_y, region_width, region_height),
        } => traffic_grid(
            Rect::new(
                origin.x + region_x,
                origin.y + region_y,
                region_width,
                region_height,
            ),
            editor.calibration.traffic,
            (token_width, token_height),
        ),
        Content::Altitude {
            retry: (retry_x, retry_y),
            ..
        } => {
            vec![Rect::new(
                origin.x + retry_x - token_width / 2.0,
                origin.y + retry_y - token_height / 2.0,
                token_width,
                token_height,
            )]
        }
    }
}

fn row_index(index: usize) -> f32 {
    u16::try_from(index).map_or_else(
        |_| {
            error!("Track space index {index} exceeds the supported range");
            f32::NAN
        },
        f32::from,
    )
}

fn traffic_overflows(editor: &Editor) -> bool {
    let Some(def) = current(editor) else {
        return false;
    };
    let Some(origin) = origin(editor, &def) else {
        return false;
    };
    let Content::Approach {
        traffic: (region_x, region_y, region_width, region_height),
    } = def.content
    else {
        return false;
    };
    let (region_x, region_y) = (origin.x + region_x, origin.y + region_y);
    let rects = token_rects(editor, &def);
    rects.iter().enumerate().any(|(i, a)| {
        a.x < region_x
            || a.y < region_y
            || a.x + a.w > region_x + region_width
            || a.y + a.h > region_y + region_height
            || rects
                .iter()
                .skip(i + 1)
                .any(|b| a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h)
    })
}

pub(super) fn draw_token(
    drawing: &mut ChildSpawnerCommands,
    editor: &Editor,
    art: &SkinArt,
    key: ArtKey,
    rect: Rect,
) {
    let b = Rect::new(
        editor.pan.x + rect.x * editor.zoom,
        editor.pan.y + rect.y * editor.zoom,
        rect.w * editor.zoom,
        rect.h * editor.zoom,
    );
    if let Some((image, _)) = art.image(key) {
        drawing.spawn(artwork::bundle(key, image, b, 0.0));
    } else {
        drawing.spawn((
            placed(b.x, b.y, b.w, b.h),
            BackgroundColor(ACCENT),
            children![text(
                if key == ArtKey::Retry {
                    "R"
                } else if key == ArtKey::Penguin {
                    "P"
                } else {
                    "A"
                },
                12.0
            )],
        ));
    }
}

fn outline(drawing: &mut ChildSpawnerCommands, editor: &Editor, rect: Rect, color: Color) {
    let mut node = placed(
        editor.pan.x + rect.x * editor.zoom,
        editor.pan.y + rect.y * editor.zoom,
        rect.w * editor.zoom,
        rect.h * editor.zoom,
    );
    node.border = UiRect::all(px(1));
    drawing.spawn((node, BorderColor::all(color), Pickable::IGNORE));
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
                if let Some(asset) = asset(editor)
                    && let Ok(def) = definition(editor, asset)
                    && let Ok((width, height)) = image_dimensions(editor, asset)
                    && let Some(origin) = origin(editor, &def)
                {
                    let index = row_index(tracks::space(editor, window(editor)));
                    draw_token(
                        drawing,
                        editor,
                        art,
                        asset.art,
                        Rect::new(0.0, index * def.row.height, width, height),
                    );
                    outline(
                        drawing,
                        editor,
                        Rect::new(origin.x, origin.y, 1.0, def.row.height),
                        ACCENT,
                    );
                    for y in [origin.y, origin.y + def.row.height] {
                        drawing.spawn((
                            placed(
                                editor.pan.x + origin.x * editor.zoom - 5.0,
                                editor.pan.y + y * editor.zoom - 5.0,
                                10.0,
                                10.0,
                            ),
                            BackgroundColor(ACCENT),
                        ));
                    }
                    super::draw_alignment(
                        drawing,
                        editor.pan
                            + Vec2::new(origin.x, origin.y + def.row.height / 2.0) * editor.zoom,
                        false,
                    );
                    for rect in token_rects(editor, &def) {
                        draw_token(drawing, editor, art, token(editor), rect);
                    }
                }
                if let Some(p) = properties(editor)
                    && editor.calibration.part != Part::Row
                {
                    if is_area(editor) {
                        outline(drawing, editor, p.bounds, ERROR_COLOR);
                        drawing.spawn((
                            placed(
                                editor.pan.x + (p.bounds.x + p.bounds.w) * editor.zoom - 5.0,
                                editor.pan.y + (p.bounds.y + p.bounds.h) * editor.zoom - 5.0,
                                10.0,
                                10.0,
                            ),
                            BackgroundColor(ACCENT),
                        ));
                    } else {
                        super::draw_alignment(
                            drawing,
                            editor.pan
                                + Vec2::new(
                                    p.bounds.x + p.bounds.w / 2.0,
                                    p.bounds.y + p.bounds.h / 2.0,
                                ) * editor.zoom,
                            true,
                        );
                    }
                }
            });
    });
}

pub(super) fn pick(editor: &mut Editor, point: Vec2) {
    let Some(p) = properties(editor) else {
        return;
    };
    let b = p.bounds;
    if editor.calibration.part == Part::Row {
        let top = Vec2::new(b.x, b.y);
        let bottom = Vec2::new(b.x, b.y + b.h);
        let hit_top = (point - top).length() * editor.zoom <= 10.0;
        let hit_bottom = (point - bottom).length() * editor.zoom <= 10.0;
        if hit_top || hit_bottom {
            editor.document.begin_gesture();
            editor.drag = Some(if hit_top {
                Drag::RowTop {
                    start: point,
                    properties: p,
                }
            } else {
                Drag::Resize {
                    start: point,
                    properties: p,
                }
            });
            return;
        }
    }
    let hit = if is_area(editor) {
        point.x >= b.x && point.x <= b.x + b.w && point.y >= b.y && point.y <= b.y + b.h
    } else if editor.calibration.part == Part::Row {
        (point.x - b.x).abs() * editor.zoom <= 10.0 && point.y >= b.y && point.y <= b.y + b.h
    } else {
        (point - Vec2::new(b.x + b.w / 2.0, b.y + b.h / 2.0)).length() * editor.zoom <= 10.0
    };
    if is_area(editor)
        && (point - Vec2::new(b.x + b.w, b.y + b.h))
            .abs()
            .max_element()
            * editor.zoom
            <= 10.0
    {
        editor.document.begin_gesture();
        editor.drag = Some(Drag::Resize {
            start: point,
            properties: p,
        });
    } else if hit {
        editor.document.begin_gesture();
        editor.drag = Some(Drag::Move {
            start: point,
            properties: p,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::asset_paths::IdKind;
    use crate::ui::layout::Layout;
    use crate::ui::skin::{ComponentKind, SkinLayout, editor::Document};
    use glide_path_rules::{Catalogue, TrafficMarker};
    use std::path::Path;

    fn editor() -> Result<Editor, String> {
        let document = Document::open(Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/board-geometry.ron"
        )))?;
        let mut editor = Editor::new(document, String::new());
        editor.calibration_screen = true;
        editor.zoom = 1.0;
        editor.pan = Vec2::ZERO;
        editor.document.skin.track_widths = vec![(Kind::Approach, 210.0), (Kind::Altitude, 150.0)];
        editor.document.skin.component_sizes = vec![
            (ComponentKind::Traffic, (40.0, 20.0)),
            (ComponentKind::Retry, (24.0, 36.0)),
        ];
        let mut source = editor.document.skin.clone();
        for (kind, id, height) in [
            (IdKind::Approach, "a", 303),
            (IdKind::Approach, "b", 495),
            (IdKind::Altitude, "c", 720),
        ] {
            source.add_id(kind, id.into(), format!("{id}.png"));
            let key = source.id_key(kind, id).ok_or("track key")?;
            let image = source
                .image_geometry(kind, id, 173, height)?
                .ok_or("geometry")?;
            source
                .track_images
                .retain(|(candidate, _)| *candidate != key);
            source.track_images.push((key, image));
            source.raw_track_sizes.push((
                key,
                (
                    173.0,
                    f32::from(u16::try_from(height).map_err(|_| "test height is too large")?),
                ),
            ));
        }
        editor.assets = super::super::sizing::catalogue(&source);
        editor.asset_context = source;
        Ok(editor)
    }

    #[test]
    fn ruler_endpoints_and_dragging_are_reversible_and_never_resize_the_image() -> Result<(), String>
    {
        let mut editor = editor()?;
        let before = editor.document.text()?;
        let original = properties(&editor).ok_or("ruler")?;
        let def = current(&editor).ok_or("definition")?;
        let tokens = row_tokens(&editor, &geometry(&editor, asset(&editor).ok_or("asset")?)?);
        let width = editor.document.skin.track_width(Kind::Approach, 173.0);
        let size = editor.document.skin.preview_rect(
            &editor.asset_context,
            asset(&editor).ok_or("asset")?.art,
            Rect::new(0.0, 0.0, 0.0, 0.0),
        );
        assert_eq!(original.bounds.h, 96.0);
        assert_eq!(original.bounds.y, 197.0);
        let top = Vec2::new(original.bounds.x, original.bounds.y);
        pick(&mut editor, top);
        let drag = editor.drag.ok_or("top endpoint drag")?;
        assert!(matches!(drag, Drag::RowTop { .. }));
        super::super::drag_to(&mut editor, drag, top + Vec2::new(0.0, -4.0));
        editor.document.finish_gesture();
        editor.drag = None;
        let measured = current(&editor).ok_or("definition")?;
        assert_eq!(measured.row.height, 100.0);
        assert_eq!(measured.row.bottom, def.row.bottom);
        assert_eq!(measured.content, def.content);
        assert_eq!(
            editor.document.skin.track_width(Kind::Approach, 173.0),
            width
        );
        assert_eq!(
            editor.document.skin.preview_rect(
                &editor.asset_context,
                asset(&editor).ok_or("asset")?.art,
                Rect::new(0.0, 0.0, 0.0, 0.0)
            ),
            size
        );
        editor.document.undo();
        assert_eq!(editor.document.text()?, before);
        editor.document.redo();
        assert_eq!(current(&editor).ok_or("definition")?, measured);
        editor.document.undo();
        let bottom = Vec2::new(original.bounds.x, original.bounds.y + original.bounds.h);
        pick(&mut editor, bottom);
        let drag = editor.drag.ok_or("bottom endpoint drag")?;
        super::super::drag_to(&mut editor, drag, bottom + Vec2::new(0.0, 2.0));
        editor.document.finish_gesture();
        editor.drag = None;
        assert_eq!(current(&editor).ok_or("definition")?.row.height, 98.0);
        assert_eq!(current(&editor).ok_or("definition")?.row.bottom, 8.0);
        editor.document.undo();
        let middle = Vec2::new(
            original.bounds.x,
            original.bounds.y + original.bounds.h / 2.0,
        );
        pick(&mut editor, middle);
        let drag = editor.drag.ok_or("line drag")?;
        super::super::drag_to(&mut editor, drag, middle + Vec2::new(10.0, -5.0));
        editor.document.finish_gesture();
        editor.drag = None;
        let moved = properties(&editor).ok_or("ruler")?;
        assert!((moved.bounds.x - original.bounds.x - 10.0).abs() <= 0.5);
        assert!((moved.bounds.y - original.bounds.y + 5.0).abs() <= 0.5);
        assert_eq!(current(&editor).ok_or("definition")?.content, def.content);
        editor.document.undo();
        assert_eq!(
            row_tokens(&editor, &geometry(&editor, asset(&editor).ok_or("asset")?)?),
            tokens
        );
        Ok(())
    }

    #[test]
    fn numeric_measurements_apply_to_the_family_and_steps_leave_the_ruler_fixed()
    -> Result<(), String> {
        let mut editor = editor()?;
        let before = editor.document.text()?;
        let values = [
            (Field::Calibration(Dimension::X), "80".into()),
            (Field::Calibration(Dimension::Bottom), "12".into()),
            (Field::Calibration(Dimension::Height), "95".into()),
        ];
        apply(&mut editor, &values)?;
        let ruler = properties(&editor).ok_or("ruler")?;
        tracks::activate(&mut editor, Action::TrackStep(1));
        assert_eq!(properties(&editor), Some(ruler));
        tracks::activate(&mut editor, Action::TrackAsset(1));
        assert_eq!(current(&editor).ok_or("family")?.row.height, 95.0);
        assert_eq!(
            geometry(&editor, asset(&editor).ok_or("asset")?)?.row_top(0),
            Some(388.0)
        );
        editor.document.undo();
        assert_eq!(editor.document.text()?, before);
        assert!(
            apply(
                &mut editor,
                &[(Field::Calibration(Dimension::Height), "0".into()),]
            )
            .is_err()
        );
        assert_eq!(editor.document.text()?, before);
        Ok(())
    }

    #[test]
    fn attachment_previews_match_gameplay_with_uniform_scaling() -> Result<(), String> {
        let mut editor = editor()?;
        let scenario = Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
            .map_err(|e| e.to_string())?
            .scenario("S00")
            .map_err(|e| e.to_string())?;
        let mut route = scenario.route;
        route.id = "a".into();
        route.segments.truncate(3);
        let source = editor.asset_context.clone();
        for marker in [TrafficMarker::Airplane, TrafficMarker::Penguin] {
            editor.calibration.penguins = marker == TrafficMarker::Penguin;
            route.traffic_marker = marker;
            for count in 0..=17 {
                route.segments.first_mut().ok_or("row")?.traffic = count;
                editor.calibration.traffic = count;
                let track = geometry(&editor, asset(&editor).ok_or("asset")?)?;
                let layout = SkinLayout(&source).route(&route);
                let artwork = layout.get(Anchor::ApproachArtwork).ok_or("artwork")?;
                let scale = artwork.w / 173.0;
                assert!((artwork.h / artwork.w - 303.0 / 173.0).abs() < 0.001);
                for (i, preview) in row_tokens(&editor, &track).iter().enumerate() {
                    let live = layout
                        .get(Anchor::SegmentTrafficPiece(0, i))
                        .ok_or("live token")?;
                    assert_rect(
                        live,
                        Rect::new(
                            artwork.x + preview.x * scale,
                            artwork.y + (track.row_top(0).ok_or("row")? + preview.y) * scale,
                            preview.w * scale,
                            preview.h * scale,
                        ),
                    );
                }
            }
        }
        activate(&mut editor, Command::Kind, None)?;
        let mut descent = scenario.descent;
        descent.id = "c".into();
        descent.steps.truncate(7);
        let track = geometry(&editor, asset(&editor).ok_or("asset")?)?;
        let preview = row_tokens(&editor, &track)
            .first()
            .copied()
            .ok_or("retry")?;
        let layout = SkinLayout(&source).descent(&descent);
        let scale = layout.width / 173.0;
        assert!((layout.height / layout.width - 720.0 / 173.0).abs() < 0.001);
        for i in 0..7 {
            let live = source.component_rect(
                ArtKey::Retry,
                layout.get(Anchor::StepRetry(i)).ok_or("retry")?,
            );
            assert_rect(
                live,
                Rect::new(
                    preview.x * scale,
                    (track.row_top(i).ok_or("row")? + preview.y) * scale,
                    preview.w * scale,
                    preview.h * scale,
                ),
            );
        }
        Ok(())
    }

    fn assert_rect(actual: Rect, expected: Rect) {
        for (a, b) in [
            (actual.x, expected.x),
            (actual.y, expected.y),
            (actual.w, expected.w),
            (actual.h, expected.h),
        ] {
            assert!((a - b).abs() < 0.001, "{actual:?} != {expected:?}");
        }
    }

    #[test]
    fn calibration_widgets_and_profile_errors_render_without_duplicate_components()
    -> Result<(), String> {
        let mut editor = editor()?;
        editor.calibration.traffic = 8;
        assert!(traffic_overflows(&editor));
        let mut world = World::new();
        let mut queue = bevy::ecs::world::CommandQueue::default();
        chrome(&mut Commands::new(&mut queue, &world), &editor);
        queue.apply(&mut world);
        let fields: Vec<_> = world.query::<&Field>().iter(&world).copied().collect();
        assert_eq!(fields.len(), 3);
        assert!(!fields.contains(&Field::SizeHeight));
        activate(&mut editor, Command::Kind, None)?;
        let before = editor.document.text()?;
        assert!(
            activate(
                &mut editor,
                Command::Profile,
                Some("[(altitude: 1, first: Captain, retry: true)]")
            )
            .is_err()
        );
        assert_eq!(editor.document.text()?, before);
        activate(
            &mut editor,
            Command::Profile,
            Some("[(altitude: 6000, first: Captain), (altitude: 0, first: FirstOfficer)]"),
        )?;
        assert!(
            geometry(&editor, asset(&editor).ok_or("asset")?)
                .is_err_and(|e| e.contains("printed profile"))
        );
        let mut queue = bevy::ecs::world::CommandQueue::default();
        chrome(&mut Commands::new(&mut queue, &world), &editor);
        queue.apply(&mut world);
        editor.document.undo();
        assert_eq!(editor.document.text()?, before);
        Ok(())
    }
}
