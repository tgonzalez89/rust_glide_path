//! Ability card geometry and gameplay preview.

use bevy::prelude::*;
use glide_path_rules::AbilityId;

use super::{
    Action, Chrome, Drawing, Editor, FOOT, Field, InspectorBody, LEFT, PANEL, RIGHT, SkinArt, TOP,
    ValidationMessage, button, field_value, placed, property_field, text,
};
use crate::ui::art::Anchor;
use crate::ui::bevy_ui::board_view::PreviewScale;
use crate::ui::bevy_ui::draw::{Paint, spawn_board};
use crate::ui::layout::{
    CARD_DISPLAY_HEIGHT, CARD_DISPLAY_WIDTH, CardLayout, CardTitleLayout, Rect,
};
use crate::ui::motion::Changes;
use crate::ui::scene;
use crate::ui::skin::SkinLayout;
use crate::ui::skin::editor::Properties;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Target {
    Title,
    Description,
    Captain,
    Officer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Dimension {
    X,
    Y,
    Width,
    Height,
    Font,
    CaptainX,
    CaptainY,
    OfficerX,
    OfficerY,
    TitleX,
    TitleY,
    TitleWidth,
    TitleHeight,
    TitleFont,
}

fn ability(editor: &Editor) -> AbilityId {
    editor.card
}

pub(super) fn value(editor: &Editor, dimension: Dimension) -> f32 {
    let card = editor.document.skin.ability_card(ability(editor));
    let title = editor.document.skin.ability_title();
    match dimension {
        Dimension::X => card.text.0,
        Dimension::Y => card.text.1,
        Dimension::Width => card.text.2,
        Dimension::Height => card.text.3,
        Dimension::Font => card.font,
        Dimension::CaptainX => card.captain.0,
        Dimension::CaptainY => card.captain.1,
        Dimension::OfficerX => card.first_officer.0,
        Dimension::OfficerY => card.first_officer.1,
        Dimension::TitleX => title.text.0,
        Dimension::TitleY => title.text.1,
        Dimension::TitleWidth => title.text.2,
        Dimension::TitleHeight => title.text.3,
        Dimension::TitleFont => title.font,
    }
}

pub(super) fn edited(editor: &Editor, values: &[(Field, String)]) -> Result<CardLayout, String> {
    let mut card = editor.document.skin.ability_card(ability(editor));
    let get = |dimension| field_value(editor, values, Field::Card(dimension));
    card.text = (
        get(Dimension::X)?,
        get(Dimension::Y)?,
        get(Dimension::Width)?,
        get(Dimension::Height)?,
    );
    card.font = get(Dimension::Font)?;
    if ability(editor) == AbilityId::WorkingTogether {
        card.captain = (get(Dimension::CaptainX)?, get(Dimension::CaptainY)?);
        card.first_officer = (get(Dimension::OfficerX)?, get(Dimension::OfficerY)?);
    }
    card.check()?;
    Ok(card)
}

pub(super) fn edited_title(
    editor: &Editor,
    values: &[(Field, String)],
) -> Result<CardTitleLayout, String> {
    let get = |dimension| field_value(editor, values, Field::Card(dimension));
    let title = CardTitleLayout {
        text: (
            get(Dimension::TitleX)?,
            get(Dimension::TitleY)?,
            get(Dimension::TitleWidth)?,
            get(Dimension::TitleHeight)?,
        ),
        font: get(Dimension::TitleFont)?,
    };
    title.check()?;
    Ok(title)
}

pub(super) fn apply(editor: &mut Editor, values: &[(Field, String)]) -> Result<(), String> {
    let card = edited(editor, values)?;
    let title = edited_title(editor, values)?;
    let ability = ability(editor);
    editor.document.edit(|skin| {
        skin.ability_cards.retain(|(id, _)| *id != ability);
        skin.ability_cards.push((ability, card));
        if skin.ability_title.is_some() || title != skin.ability_title() {
            skin.ability_title = Some(title);
        }
    })
}

pub(super) fn is_area(editor: &Editor) -> bool {
    matches!(editor.card_target, Target::Title | Target::Description)
}

pub(super) fn properties(editor: &Editor) -> Properties {
    properties_for(editor, editor.card_target)
}

fn properties_for(editor: &Editor, target: Target) -> Properties {
    let card = editor.document.skin.ability_card(ability(editor));
    let die_width = CARD_DISPLAY_WIDTH * 92.0 / 522.0;
    let die_height = CARD_DISPLAY_HEIGHT * 92.0 / 344.0;
    let tuple = match target {
        Target::Title => editor.document.skin.ability_title().text,
        Target::Description => card.text,
        Target::Captain => (
            card.captain.0 - die_width / 2.0,
            card.captain.1 - die_height / 2.0,
            die_width,
            die_height,
        ),
        Target::Officer => (
            card.first_officer.0 - die_width / 2.0,
            card.first_officer.1 - die_height / 2.0,
            die_width,
            die_height,
        ),
    };
    Properties {
        bounds: Rect::new(tuple.0, tuple.1, tuple.2, tuple.3),
        angle: None,
        step: None,
    }
}

pub(super) fn change(editor: &mut Editor, p: Properties) -> Result<(), String> {
    let target = editor.card_target;
    let ability = ability(editor);
    let rect = (p.bounds.x, p.bounds.y, p.bounds.w, p.bounds.h);
    editor.document.edit(|skin| {
        if target == Target::Title {
            let mut title = skin.ability_title();
            title.text = rect;
            skin.ability_title = Some(title);
        } else {
            let mut card = skin.ability_card(ability);
            match target {
                Target::Description => card.text = rect,
                Target::Captain => card.captain = (rect.0 + rect.2 / 2.0, rect.1 + rect.3 / 2.0),
                Target::Officer => {
                    card.first_officer = (rect.0 + rect.2 / 2.0, rect.1 + rect.3 / 2.0);
                }
                Target::Title => {}
            }
            skin.ability_cards.retain(|(id, _)| *id != ability);
            skin.ability_cards.push((ability, card));
        }
    })
}

pub(super) fn point(editor: &Editor, point: Vec2) -> Result<Vec2, &'static str> {
    let board = scene::card_preview(ability(editor), &SkinLayout(&editor.document.skin));
    let card = board
        .layout
        .get(Anchor::Card(0))
        .ok_or("Card preview has no card geometry")?;
    Ok(Vec2::new(
        (point.x - card.x) * CARD_DISPLAY_WIDTH / card.w,
        (point.y - card.y) * CARD_DISPLAY_HEIGHT / card.h,
    ))
}

pub(super) fn pick(editor: &mut Editor, point: Vec2) {
    let previous = editor.card_target;
    let mut targets = vec![Target::Title, Target::Description];
    if ability(editor) == AbilityId::WorkingTogether {
        targets.splice(0..0, [Target::Captain, Target::Officer]);
    }
    for target in targets {
        editor.card_target = target;
        let p = properties(editor);
        if point.x >= p.bounds.x
            && point.x <= p.bounds.x + p.bounds.w
            && point.y >= p.bounds.y
            && point.y <= p.bounds.y + p.bounds.h
        {
            editor.document.begin_gesture();
            editor.drag = Some(super::Drag::Move {
                start: point,
                properties: p,
            });
            editor.refresh();
            return;
        }
    }
    editor.card_target = previous;
}

pub(super) fn reset(editor: &mut Editor) {
    let ability = ability(editor);
    editor.message = match editor
        .document
        .edit(|skin| skin.ability_cards.retain(|(id, _)| *id != ability))
    {
        Ok(()) => "Restored inherited card properties.".into(),
        Err(error) => format!("Not applied: {error}"),
    };
}

pub(super) fn bounds(editor: &Editor) -> Rect {
    let board = scene::card_preview(ability(editor), &SkinLayout(&editor.document.skin));
    Rect::new(0.0, 0.0, board.layout.width, board.layout.height)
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
                row_gap: px(5),
                padding: UiRect::all(px(8)),
                ..default()
            },
            BackgroundColor(PANEL),
        ))
        .with_children(|list| {
            list.spawn(text("Ability cards", 18.0));
            for ability in AbilityId::ALL {
                let prefix = if editor.card == ability { "> " } else { "" };
                list.spawn(button(
                    Action::Card(ability),
                    format!("{prefix}{}", ability.name()),
                ));
            }
        });
    commands.spawn((
        Chrome,
        Node {
            position_type: PositionType::Absolute,
            top: px(TOP),
            right: px(12),
            bottom: px(FOOT),
            width: px(RIGHT - 24.0),
            overflow: Overflow::clip(),
            ..default()
        },
        BackgroundColor(PANEL),
    )).with_children(|panel| {
        panel.spawn((
            InspectorBody,
            Node { width: percent(100), flex_direction: FlexDirection::Column, row_gap: px(4), padding: UiRect::all(px(8)), ..default() },
            UiTransform::from_translation(Val2::px(0.0, -editor.inspector_scroll)),
        )).with_children(|inspector| {
            inspector.spawn(text("Text box (464 x 306 reference)", 15.0));
            for (dimension, label) in [
                (Dimension::X, "X"), (Dimension::Y, "Y"),
                (Dimension::Width, "Width"), (Dimension::Height, "Height"),
                (Dimension::Font, "Font size"),
            ] {
                property_field(inspector, editor, Field::Card(dimension), label, true);
            }
            if ability(editor) == AbilityId::WorkingTogether {
                inspector.spawn(text("Die centres", 15.0));
                for (dimension, label) in [
                    (Dimension::CaptainX, "CPT X"), (Dimension::CaptainY, "CPT Y"),
                    (Dimension::OfficerX, "FO X"), (Dimension::OfficerY, "FO Y"),
                ] {
                    property_field(inspector, editor, Field::Card(dimension), label, true);
                }
            }
            inspector.spawn(text("Title box (shared by all cards)", 15.0));
            for (dimension, label) in [
                (Dimension::TitleX, "X"), (Dimension::TitleY, "Y"),
                (Dimension::TitleWidth, "Width"), (Dimension::TitleHeight, "Height"),
                (Dimension::TitleFont, "Font size"),
            ] {
                property_field(inspector, editor, Field::Card(dimension), label, true);
            }
            inspector.spawn(button(Action::Apply, "Apply properties"));
            inspector.spawn(button(Action::CardReset, "Restore inherited"));
            inspector.spawn(button(Action::TitleReset, "Restore inherited title"));
            inspector.spawn((ValidationMessage, text("", 12.0)));
            inspector.spawn(text("Enter applies. Mouse wheel zooms; middle-drag pans. Save writes card settings.", 12.0));
        });
    });
}

#[expect(
    clippy::too_many_lines,
    reason = "The card preview and its editable overlays share the same coordinates"
)]
pub(super) fn draw(commands: &mut Commands, parent: Entity, editor: &Editor, art: &SkinArt) {
    let mut preview_art = art.clone();
    preview_art
        .skin
        .component_sizes
        .clone_from(&editor.document.skin.component_sizes);
    preview_art
        .skin
        .inherited_sizes
        .clone_from(&editor.document.skin.inherited_sizes);
    preview_art.skin.ability_title = Some(editor.document.skin.ability_title());
    let id = ability(editor);
    let card = editor.document.skin.ability_card(id);
    preview_art
        .skin
        .ability_cards
        .retain(|(candidate, _)| *candidate != id);
    preview_art.skin.ability_cards.push((id, card));
    let mut board = scene::card_preview(id, &SkinLayout(&preview_art.skin));
    if !editor.samples {
        board
            .elements
            .retain(|element| !matches!(element.at, Anchor::CardDie(..)));
    }
    let changes = Changes::default();
    let size = Vec2::new(board.layout.width, board.layout.height) * editor.zoom;
    let position = editor.pan;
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
                drawing
                    .spawn((placed(position.x, position.y, size.x, size.y),))
                    .with_children(|root| {
                        root.spawn((placed(0.0, 0.0, size.x, size.y), PreviewScale(editor.zoom)))
                            .with_children(|preview| {
                                spawn_board(
                                    preview,
                                    &board,
                                    Paint {
                                        art: &preview_art,
                                        anchors: false,
                                        changes: &changes,
                                    },
                                );
                            });
                        if let Some(card_rect) = board.layout.get(Anchor::Card(0)) {
                            let sx = card_rect.w * editor.zoom / CARD_DISPLAY_WIDTH;
                            let sy = card_rect.h * editor.zoom / CARD_DISPLAY_HEIGHT;
                            for target in [
                                Target::Title,
                                Target::Description,
                                Target::Captain,
                                Target::Officer,
                            ] {
                                if matches!(target, Target::Captain | Target::Officer)
                                    && id != AbilityId::WorkingTogether
                                {
                                    continue;
                                }
                                let p = properties_for(editor, target);
                                let mut outline = placed(
                                    card_rect.x * editor.zoom + p.bounds.x * sx,
                                    card_rect.y * editor.zoom + p.bounds.y * sy,
                                    p.bounds.w * sx,
                                    p.bounds.h * sy,
                                );
                                outline.border = UiRect::all(px(if target == editor.card_target {
                                    2
                                } else {
                                    1
                                }));
                                root.spawn((
                                    outline,
                                    BorderColor::all(Color::srgb(1.0, 0.85, 0.15)),
                                    Pickable::IGNORE,
                                ));
                                if target == editor.card_target && is_area(editor) {
                                    root.spawn((
                                        placed(
                                            card_rect.x * editor.zoom
                                                + (p.bounds.x + p.bounds.w) * sx
                                                - 4.0,
                                            card_rect.y * editor.zoom
                                                + (p.bounds.y + p.bounds.h) * sy
                                                - 4.0,
                                            8.0,
                                            8.0,
                                        ),
                                        BackgroundColor(Color::srgb(1.0, 0.85, 0.15)),
                                        Pickable::IGNORE,
                                    ));
                                }
                            }
                        }
                    });
            });
    });
}
