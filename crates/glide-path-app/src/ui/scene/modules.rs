//! The modules board: a widget per module with state, badges for the rest and this round's
//! weather, and the ability cards.

use glide_path_rules::{AbilityState, CockpitView, ModuleTag, Seat, Step, Weather};

use super::{BoardScene, Element, Input, Look};
use crate::ui::art::{Anchor, ArtKey, Board, module_name};
use crate::ui::layout::{Layout, Row};

/// The fuel gauge shows at most this many units.
const MAX_FUEL_CELLS: usize = 30;

/// Build the modules board (an empty board when nothing is in play).
pub(super) fn modules(input: Input<'_>, layout: &impl Layout, illustrated: &[Board]) -> BoardScene {
    let view = input.view;
    let mut rows = Vec::new();
    let mut elements = Vec::new();
    if !illustrated.contains(&Board::Fuel) {
        fuel(view, &mut rows, &mut elements);
    }
    if !illustrated.contains(&Board::Trainee) {
        trainee(view, &mut rows, &mut elements);
    }
    if !illustrated.contains(&Board::Wind) {
        wind(view, &mut rows, &mut elements);
    }
    if !illustrated.contains(&Board::Icy) {
        icy(view, &mut rows, &mut elements);
    }
    if !illustrated.contains(&Board::Faults) {
        faults(view, &mut rows, &mut elements);
    }
    badges(view, &mut rows, &mut elements);
    cards(input, &mut rows, &mut elements);
    let mut board = BoardScene::new(layout.modules(&rows));
    for (index, ability) in view.abilities.in_play.iter().enumerate() {
        configure_card(
            &mut board.layout,
            index,
            layout.ability_card(*ability),
            layout.ability_title(),
        );
    }
    board.elements.extend(elements);
    board
}

fn configure_card(
    board: &mut crate::ui::layout::BoardLayout,
    index: usize,
    geometry: crate::ui::layout::CardLayout,
    title: crate::ui::layout::CardTitleLayout,
) {
    let Some(card) = board.get(Anchor::Card(index)) else {
        return;
    };
    let sx = card.w / crate::ui::layout::CARD_DISPLAY_WIDTH;
    let sy = card.h / crate::ui::layout::CARD_DISPLAY_HEIGHT;
    let (x, y, w, h) = title.text;
    board.replace(
        Anchor::CardTitle(index),
        crate::ui::layout::Rect::new(card.x + x * sx, card.y + y * sy, w * sx, h * sy),
    );
    let (x, y, w, h) = geometry.text;
    board.replace(
        Anchor::CardDescription(index),
        crate::ui::layout::Rect::new(card.x + x * sx, card.y + y * sy, w * sx, h * sy),
    );
    for (seat, (x, y)) in [
        (Seat::Captain, geometry.captain),
        (Seat::FirstOfficer, geometry.first_officer),
    ] {
        let width = card.w * 92.0 / 522.0;
        let height = card.h * 92.0 / 344.0;
        board.replace(
            Anchor::CardDie(index, seat),
            crate::ui::layout::Rect::new(
                card.x + x * sx - width / 2.0,
                card.y + y * sy - height / 2.0,
                width,
                height,
            ),
        );
    }
}

#[cfg(feature = "bevy")]
pub(crate) fn card_preview(
    ability: glide_path_rules::AbilityId,
    layout: &impl Layout,
) -> BoardScene {
    let mut board = BoardScene::new(layout.modules(&[Row::Cards(1)]));
    board.elements.clear();
    configure_card(
        &mut board.layout,
        0,
        layout.ability_card(ability),
        layout.ability_title(),
    );
    let (title, description) = card_text(ability);
    board
        .elements
        .push(Element::new(ArtKey::Ability(ability), "", Anchor::Card(0)));
    board
        .elements
        .push(Element::new(ArtKey::CardTitle, title, Anchor::CardTitle(0)));
    board.elements.push(Element::new(
        ArtKey::CardDescription,
        card_paragraphs(description),
        Anchor::CardDescription(0),
    ));
    if ability == glide_path_rules::AbilityId::WorkingTogether {
        for seat in [Seat::Captain, Seat::FirstOfficer] {
            board.elements.push(Element::new(
                ArtKey::Die(seat, 3),
                "3",
                Anchor::CardDie(0, seat),
            ));
        }
    }
    board
}

fn card_paragraphs(description: &str) -> String {
    description
        .split("\n\n")
        .map(|paragraph| paragraph.lines().collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// A widget's plate and its readout.
fn widget(
    tag: ModuleTag,
    hint: &str,
    readout: String,
    cells: usize,
    rows: &mut Vec<Row>,
) -> [Element; 2] {
    rows.push(Row::Widget { tag, cells });
    let title = module_name(tag).to_uppercase();
    [
        Element::new(ArtKey::Module(tag), title, Anchor::Module(tag)).hint(hint),
        Element::new(ArtKey::Readout, readout, Anchor::ModuleReadout(tag)).hint(hint),
    ]
}

fn fuel(view: &CockpitView, rows: &mut Vec<Row>, out: &mut Vec<Element>) {
    let Some(fuel) = &view.modules.fuel else {
        return;
    };
    let (tag, hint) = if fuel.leak {
        (
            ModuleTag::FuelLeak,
            "Fuel leak: the Fuel slot is closed; uneven Thrust dice burn the difference plus 1. Passing 0 reaches X and loses the flight.",
        )
    } else {
        (
            ModuleTag::Fuel,
            "Fuel: a die on the Fuel slot burns its value; a round without one burns more. Passing 0 reaches X and loses the flight.",
        )
    };
    let readout = if fuel.leak {
        format!("{} left, uneven Thrust leaks", fuel.level_label())
    } else if fuel.fed {
        format!("{} left, fed this round", fuel.level_label())
    } else {
        format!(
            "{} left, {} burn at round end unless fed",
            fuel.level_label(),
            view.tuning.fuel_penalty
        )
    };
    let cells = usize::try_from(view.tuning.fuel)
        .unwrap_or(0)
        .min(MAX_FUEL_CELLS);
    out.extend(widget(tag, hint, readout, cells, rows));
    for n in 0..cells {
        let filled = i16::try_from(n).is_ok_and(|n| n < fuel.level);
        let look = if filled { Look::Idle } else { Look::Disabled };
        out.push(
            Element::new(ArtKey::FuelCell, "", Anchor::ModuleCell(tag, n))
                .look(look)
                .hint(format!(
                    "Fuel {} of {}.",
                    fuel.level_label(),
                    view.tuning.fuel
                )),
        );
    }
}

fn trainee(view: &CockpitView, rows: &mut Vec<Row>, out: &mut Vec<Element>) {
    let Some(trainee) = &view.modules.trainee else {
        return;
    };
    let tag = ModuleTag::Trainee;
    let hint =
        "Trainee: a die on your Training slot puts the token from your end of the row on a slot.";
    let readout = match trainee.next_for(view.me) {
        Some(next) => format!("your next token: {next}"),
        None => "no tokens left".to_owned(),
    };
    out.extend(widget(tag, hint, readout, trainee.row.len(), rows));
    let mine = match view.me {
        Seat::Captain => 0,
        Seat::FirstOfficer => trainee.row.len().saturating_sub(1),
    };
    for (n, value) in trainee.row.iter().enumerate() {
        let look = if n == mine {
            Look::Selected
        } else {
            Look::Idle
        };
        out.push(
            Element::new(
                ArtKey::TraineeToken(*value),
                value.to_string(),
                Anchor::ModuleCell(tag, n),
            )
            .look(look)
            .hint(format!(
                "Trainee token {value}. CPT takes from the left end, FO from the right."
            )),
        );
    }
}

fn wind(view: &CockpitView, rows: &mut Vec<Row>, out: &mut Vec<Element>) {
    let Some(wind) = &view.modules.wind else {
        return;
    };
    let tag = ModuleTag::Wind;
    let hint = "Wind: the dial turns with the tilt, and its value changes the speed.";
    let readout = format!("speed {:+} now", wind.modifier());
    out.extend(widget(tag, hint, readout, wind.values.len(), rows));
    for (n, value) in wind.values.iter().enumerate() {
        let look = if n == wind.position {
            Look::Selected
        } else {
            Look::Idle
        };
        out.push(
            Element::new(
                ArtKey::WindCell,
                format!("{value:+}"),
                Anchor::ModuleCell(tag, n),
            )
            .look(look)
            .hint(format!(
                "Wind {value:+} to the speed while the dial points here."
            )),
        );
    }
}

fn icy(view: &CockpitView, rows: &mut Vec<Row>, out: &mut Vec<Element>) {
    let Some(icy) = &view.modules.icy else {
        return;
    };
    let tag = ModuleTag::IcyRunway;
    let hint = "Icy runway: complete each rung in order. The top space is Captain-only; either pilot may use the bottom space. The last rung gives the final brake rating.";
    let readout = format!(
        "{}/{} rungs, all give brakes {}",
        icy.completed,
        icy.rungs.len(),
        icy.final_rating
    );
    out.extend(widget(tag, hint, readout, icy.rungs.len(), rows));
    for (n, value) in icy.rungs.iter().enumerate() {
        let done = n < icy.completed;
        let state = if done { "completed" } else { "to do" };
        out.push(
            Element::new(
                ArtKey::Rung(done),
                value.to_string(),
                Anchor::ModuleCell(tag, n),
            )
            .hint(format!("Rung {}: two {value}s, {state}.", n + 1)),
        );
    }
}

fn faults(view: &CockpitView, rows: &mut Vec<Row>, out: &mut Vec<Element>) {
    let Some(faults) = &view.modules.faults else {
        return;
    };
    let tag = ModuleTag::SystemFaults;
    let hint = "System faults: revealed faults put a station out until a matching die clears them.";
    let readout = format!(
        "{} active, {} face down",
        faults.active.len(),
        faults.hidden.len()
    );
    let cells = faults.active.len() + faults.hidden.len();
    out.extend(widget(tag, hint, readout, cells, rows));
    for (n, fault) in faults.active.iter().enumerate() {
        out.push(
            Element::new(
                ArtKey::Fault(Some(*fault)),
                format!("{} {}", fault.name(), fault.target()),
                Anchor::ModuleCell(tag, n),
            )
            .hint(fault.to_string()),
        );
    }
    for n in faults.active.len()..cells {
        out.push(
            Element::new(ArtKey::Fault(None), "?", Anchor::ModuleCell(tag, n))
                .hint("A face-down fault, revealed during the flight."),
        );
    }
}

/// Modules without state, and this round's weather.
fn badges(view: &CockpitView, rows: &mut Vec<Row>, out: &mut Vec<Element>) {
    let m = &view.modules;
    let mut badges: Vec<(ArtKey, String, String)> = Vec::new();
    if let Some(timer) = m.timer {
        badges.push((
            ArtKey::Badge(ModuleTag::Timer),
            format!("Timer {} s", timer.as_secs()),
            format!(
                "Timer: each round's dice must be placed within {} seconds.",
                timer.as_secs()
            ),
        ));
    }
    let flags = [
        (
            m.radio_silence,
            ModuleTag::RadioSilence,
            "Radio silence: a marked route space skips the next briefing.",
        ),
        (
            m.engine_out,
            ModuleTag::EngineOut,
            "Engines out: Thrust is closed, each pilot places one fewer die, and the plane advances 1 each round.",
        ),
        (
            m.stuck_gear,
            ModuleTag::StuckGear,
            "Stuck gear: the Gear is blocked.",
        ),
        (
            m.late_clearance,
            ModuleTag::LateClearance,
            "Late clearance: the flight started below the first altitude space.",
        ),
    ];
    for (on, tag, hint) in flags {
        if on {
            badges.push((
                ArtKey::Badge(tag),
                module_name(tag).to_owned(),
                hint.to_owned(),
            ));
        }
    }
    for weather in view.weather() {
        let hint = match weather {
            Weather::Turbulence => {
                "Turbulence this round: each placement rerolls the pilot's other dice."
            }
            Weather::LowVisibility => {
                "Low visibility this round: some dice stay in reserve until later."
            }
        };
        badges.push((
            ArtKey::Weather(*weather),
            format!("{weather:?}"),
            hint.to_owned(),
        ));
    }
    if badges.is_empty() {
        return;
    }
    rows.push(Row::Badges(badges.len()));
    for (n, (art, label, hint)) in badges.into_iter().enumerate() {
        out.push(Element::new(art, label, Anchor::Badge(n)).hint(hint));
    }
}

/// The ability cards; a card that may be used now is clickable.
fn cards(input: Input<'_>, rows: &mut Vec<Row>, out: &mut Vec<Element>) {
    let view = input.view;
    let abilities = &view.abilities.in_play;
    if abilities.is_empty() {
        return;
    }
    rows.push(Row::Cards(abilities.len()));
    for (n, ability) in abilities.iter().enumerate() {
        let in_progress = matches!(
            &view.phase,
            glide_path_rules::Phase::Window { window, .. } if window.ability() == *ability
        );
        let (state, look) = match (in_progress, view.ability_state(*ability)) {
            (true, _) => ("in progress", Look::Idle),
            (false, Some(AbilityState::Passive)) => ("always on", Look::Idle),
            (false, Some(AbilityState::Ready)) => ("ready", Look::Idle),
            (false, Some(AbilityState::Used) | None) => ("used", Look::Disabled),
        };
        let id = *ability;
        let (title, description) = card_text(id);
        out.push(
            Element::new(
                ArtKey::Ability(id),
                format!("{title}\n{description}"),
                Anchor::Card(n),
            )
            .look(look)
            .hint(format!("{}: {} ({state})", id.name(), id.summary()))
            .pick(input.find(|step| *step == Step::Ability(id))),
        );
        let pick = input.find(|step| *step == Step::Ability(id));
        let hint = format!("{}: {} ({state})", id.name(), id.summary());
        out.push(
            Element::new(ArtKey::CardTitle, title, Anchor::CardTitle(n))
                .hint(&hint)
                .pick(pick)
                .look(look),
        );
        out.push(
            Element::new(
                ArtKey::CardDescription,
                card_paragraphs(description),
                Anchor::CardDescription(n),
            )
            .hint(&hint)
            .pick(pick)
            .look(look),
        );
        if *ability == glide_path_rules::AbilityId::WorkingTogether
            && let glide_path_rules::Phase::Window {
                window: glide_path_rules::Window::WorkingTogether { by, value, .. },
                ..
            } = view.phase
        {
            out.push(
                Element::new(
                    ArtKey::Die(by, value),
                    value.to_string(),
                    Anchor::CardDie(n, by),
                )
                .hint(format!("{by} offered a {value}.")),
            );
        }
    }
}

fn card_text(ability: glide_path_rules::AbilityId) -> (&'static str, &'static str) {
    use glide_path_rules::AbilityId;
    match ability {
        AbilityId::Anticipation => (
            "ANTICIPATION",
            "Each round, before placing their 1st die,\nthe First Player may choose to retry\none of their dice.",
        ),
        AbilityId::Adaptation => (
            "ADAPTATION",
            "Once per game, each player can\nturn on of their unplayed dice\nto its opposite face.",
        ),
        AbilityId::Mastery => (
            "MASTERY",
            "If you play 2 dice with the same value on\nthe Thrust, immediately gain a Retry\ntoken (only if a token is available).",
        ),
        AbilityId::Synchronisation => (
            "SYNCHRONISATION",
            "Once per round, if you have placed at least\none die on Landing Gear and one die on\nFlaps, the First Officer immediately rolls the\nTraffic die. They then place it on any empty\nspace on the Control Panel regardless\nof its colour, and apply its effect as if it\nwere a normal die.",
        ),
        AbilityId::WorkingTogether => (
            "WORKING TOGETHER",
            "Once per round, at any time, a player may place one of\ntheir dice onto this Skill. The other player MUST also place\none of their dice on this skill (if they have one available).\n\nThe players swap the values of\nthe 2 dice, then take them back.",
        ),
        AbilityId::Control => (
            "CONTROL",
            "If you play 2 dice of the\nsame value on the Attitude,\nimmediately gain a Focus token\n(only if a token is available).",
        ),
    }
}
