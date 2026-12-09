//! Building the screen for the current phase: the menus, the waiting screen, or the game.

use std::net::IpAddr;

use bevy::prelude::*;
use bevy::text::TextReadWriteMode;
use tabletop_menu::{ItemKind, Menu, MenuItem};
use tabletop_table::{PublicIp, ShareInfo};

use super::animate::{DESIGN_SIZE, DesignSize};
use super::draw::{Paint, SkinArt, module_color, tier_color};
use super::play::{AbilityScroll, PanelScrolls, SideScroll, prepare_scene, spawn_playing};
use super::state::{MenuText, Phase, ScreenRoot, Shared, UiAction, Waiting};
use super::widgets::{
    ROW_WIDTH, button, button_sized, heading, label, message_text, note, row, text_box,
};
use super::{DIM_TEXT, PANEL, TEXT_COLOR};
use crate::menu::{Briefing, GpMenu, Screen};
use crate::ui::art::module_name;

/// Text on a coloured chip.
const CHIP_TEXT: Color = Color::srgb(0.08, 0.09, 0.12);

/// Rebuild the screen when the phase or the menu changed.
#[expect(
    clippy::needless_pass_by_value,
    reason = "Bevy passes system parameters by value"
)]
#[expect(
    clippy::too_many_arguments,
    reason = "Screen rebuilding preserves both independently scrolled panels"
)]
pub(super) fn rebuild_screen(
    mut commands: Commands,
    shared: Res<Shared>,
    roots: Query<Entity, With<ScreenRoot>>,
    ability_scroll: Query<&ScrollPosition, With<AbilityScroll>>,
    side_scroll: Query<&ScrollPosition, With<SideScroll>>,
    art: Res<SkinArt>,
    mut design: ResMut<DesignSize>,
    mut drawn: Local<Option<(u64, u64)>>,
) {
    let Ok(mut guard) = shared.0.lock() else {
        return;
    };
    let state = &mut *guard;
    let key = state.screen_key();
    if *drawn == Some(key) {
        return;
    }
    *drawn = Some(key);
    let scrolls = PanelScrolls {
        side: side_scroll
            .single()
            .map_or(Vec2::ZERO, |position| position.0),
        abilities: ability_scroll
            .single()
            .map_or(Vec2::ZERO, |position| position.0),
    };
    design.0 = DESIGN_SIZE;
    for root in &roots {
        commands.entity(root).despawn();
    }
    let centred = Node {
        width: percent(100),
        height: percent(100),
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        row_gap: px(10),
        ..default()
    };
    match &mut state.phase {
        Phase::Menu => {
            commands
                .spawn((
                    ScreenRoot,
                    Node {
                        justify_content: JustifyContent::FlexStart,
                        padding: UiRect::top(px(60)),
                        ..centred
                    },
                ))
                .with_children(|parent| spawn_menu(parent, &state.menu));
        }
        Phase::Waiting(waiting) => {
            commands
                .spawn((ScreenRoot, centred))
                .with_children(|parent| spawn_waiting(parent, waiting));
        }
        Phase::Playing(playing) => {
            let (scene, changes) = prepare_scene(playing, &art);
            if let Some(view) = playing.flight.view() {
                for message in art.skin.live_diagnostics(view) {
                    if playing.skin_reported.insert(message.clone()) {
                        warn!("{message}");
                        playing.skin_warning = Some(message.clone());
                        playing.narrate([crate::flight::Line::Notice(message)]);
                    }
                }
            }
            let paint = Paint {
                art: &art,
                anchors: state.show_anchors,
                changes: &changes,
            };
            commands
                .spawn((
                    ScreenRoot,
                    Node {
                        width: percent(100),
                        height: percent(100),
                        min_height: px(0),
                        ..default()
                    },
                ))
                .with_children(|parent| {
                    spawn_playing(
                        parent,
                        playing,
                        &state.menu,
                        paint,
                        scene.as_ref(),
                        &scrolls,
                    );
                });
        }
    }
}

/// Setup progress, the addresses to share when hosting, and the way out.
fn spawn_waiting(parent: &mut ChildSpawnerCommands, waiting: &Waiting) {
    parent.spawn(heading("Getting ready...".to_owned(), 30.0));
    for line in waiting.progress.iter().rev().take(6).rev() {
        parent.spawn(note(line.clone()));
    }
    if let Some(share) = &waiting.share {
        spawn_share(parent, share, waiting.copied);
    }
    if waiting.early {
        parent.spawn(button(
            UiAction::StartNow,
            "Start now (the computer flies for the other pilot until they are back)".to_owned(),
        ));
    }
    parent.spawn(button(UiAction::CancelWaiting, "Cancel".to_owned()));
}

/// The addresses a host shares, each selectable and with a Copy button.
fn spawn_share(parent: &mut ChildSpawnerCommands, share: &ShareInfo, copied: Option<IpAddr>) {
    parent.spawn(note(
        "Tell the other pilot one of these addresses and the port:".to_owned(),
    ));
    let public = match share.public() {
        PublicIp::Found(ip) => Some(*ip),
        PublicIp::LookingUp | PublicIp::Unavailable => None,
    };
    let rows = [
        ("Local network", share.local_text(), share.local),
        ("Internet", share.public_text(), public),
        ("Port", share.port.to_string(), None),
    ];
    for (name, value, ip) in rows {
        parent.spawn(row()).with_children(|row| {
            row.spawn(label(name.to_owned()));
            row.spawn(text_box(value, TextReadWriteMode::ReadOnly));
            if let Some(ip) = ip {
                let text = if copied == Some(ip) { "Copied" } else { "Copy" };
                row.spawn(button_sized(UiAction::Copy(ip), text.to_owned(), px(100)));
            }
        });
    }
    parent.spawn((
        Text::new(share.internet_note()),
        TextFont::from_font_size(17.0),
        TextColor(DIM_TEXT),
        TextLayout::justify(Justify::Center),
        Node {
            max_width: px(ROW_WIDTH),
            ..default()
        },
    ));
}

fn spawn_menu(parent: &mut ChildSpawnerCommands, menu: &Menu<GpMenu>) {
    parent.spawn(heading(menu.title(), 34.0));
    spawn_menu_items(parent, menu);
    if matches!(menu.screen(), Screen::Local | Screen::Host)
        && let Some(briefing) = menu.spec().settings.briefing()
    {
        spawn_scenario_card(parent, &briefing);
    }
}

/// The menu's items, its message line, and the Escape hint.
pub(super) fn spawn_menu_items(parent: &mut ChildSpawnerCommands, menu: &Menu<GpMenu>) {
    for (index, item) in menu.items().into_iter().enumerate() {
        spawn_item(parent, index, item);
    }
    parent.spawn(message_text());
    if menu.can_go_back() {
        parent.spawn((
            Text::new("Esc: back"),
            TextFont::from_font_size(16.0),
            TextColor(DIM_TEXT),
        ));
    }
}

/// The selected scenario's details, in a panel above the settings.
/// The selected scenario as a card: a stripe and badge in the tier's colour, the route and
/// descent, a chip per module, and the number of abilities.
fn spawn_scenario_card(parent: &mut ChildSpawnerCommands, briefing: &Briefing) {
    let info = &briefing.info;
    let tier = tier_color(info.tier);
    parent
        .spawn((
            Node {
                width: px(ROW_WIDTH),
                border: UiRect::left(px(8)),
                border_radius: BorderRadius::all(px(8)),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(12)),
                row_gap: px(8),
                ..default()
            },
            BackgroundColor(PANEL),
            BorderColor::all(tier),
        ))
        .with_children(|card| {
            card.spawn(Node {
                align_items: AlignItems::Center,
                column_gap: px(10),
                ..default()
            })
            .with_children(|title| {
                title.spawn((
                    Text::new(format!("{}  {}", info.id, info.name)),
                    TextFont::from_font_size(24.0),
                    TextColor(TEXT_COLOR),
                    Node {
                        flex_grow: 1.0,
                        ..default()
                    },
                ));
                title.spawn(chip(info.tier.to_string().to_uppercase(), tier));
            });
            let mut track = Vec::new();
            if let Some((name, segments)) = &briefing.route {
                track.push(format!("Route: {name}, {segments} segments"));
            }
            if let Some((name, steps)) = &briefing.descent {
                track.push(format!("Descent: {name}, {steps} steps"));
            }
            if !track.is_empty() {
                card.spawn(note(track.join("   ")));
            }
            card.spawn(Node {
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                column_gap: px(6),
                row_gap: px(6),
                ..default()
            })
            .with_children(|chips| {
                if info.modules.is_empty() {
                    chips.spawn(note("No modules".to_owned()));
                }
                for tag in &info.modules {
                    let name = if *tag == glide_path_rules::ModuleTag::Wind && info.wind_reverse {
                        "Wind (reversed)"
                    } else {
                        module_name(*tag)
                    };
                    chips.spawn(chip(name.to_owned(), module_color(*tag)));
                }
                let abilities = match info.abilities {
                    0 => "no special abilities".to_owned(),
                    1 => "1 special ability".to_owned(),
                    n => format!("{n} special abilities"),
                };
                chips.spawn(note(format!("   {abilities}")));
            });
        });
}

/// A small coloured label.
fn chip(text: String, color: Color) -> impl Bundle {
    (
        Node {
            padding: UiRect::axes(px(8), px(3)),
            border_radius: BorderRadius::all(px(4)),
            ..default()
        },
        BackgroundColor(color),
        children![(
            Text::new(text),
            TextFont::from_font_size(15.0),
            TextColor(CHIP_TEXT),
        )],
    )
}

fn spawn_item(parent: &mut ChildSpawnerCommands, index: usize, item: MenuItem<GpMenu>) {
    match item.kind {
        ItemKind::Choice {
            field,
            options,
            selected,
            ..
        } => {
            let count = options.len().max(1);
            let previous = (selected + count - 1) % count;
            let value = options.get(selected).cloned().unwrap_or_default();
            let mut choice_row = row();
            choice_row.align_items = AlignItems::FlexStart;
            if field == crate::menu::Field::Scenario {
                choice_row.height = px(76);
                choice_row.overflow = Overflow::clip();
            }
            parent.spawn(choice_row).with_children(|row| {
                row.spawn(label(item.label));
                row.spawn(button_sized(
                    UiAction::Choose {
                        item: index,
                        option: previous,
                    },
                    "<".to_owned(),
                    px(44),
                ));
                // Clicking the value steps forward, like the arrow on its right. It fills
                // the row and shrinks to leave room for the arrows.
                row.spawn(button_sized(UiAction::MenuItem(index), value, percent(100)));
                row.spawn(button_sized(
                    UiAction::MenuItem(index),
                    ">".to_owned(),
                    px(44),
                ));
            });
        }
        ItemKind::Text { value, .. } => {
            parent.spawn(row()).with_children(|row| {
                row.spawn(label(item.label));
                row.spawn((
                    text_box(value, TextReadWriteMode::Editable),
                    MenuText(index),
                ));
            });
        }
        ItemKind::Open(_) | ItemKind::Back | ItemKind::Home | ItemKind::Action(_) => {
            parent.spawn(button(UiAction::MenuItem(index), item.label));
        }
    }
}
