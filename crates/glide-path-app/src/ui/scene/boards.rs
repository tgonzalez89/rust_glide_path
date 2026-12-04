//! Each board's elements.

use glide_path_rules::{CockpitView, SeatRule, Slot, StationKind, Step};

use super::hints;
use super::{BoardScene, Click, Element, Input, Look};
use crate::ui::art::{Anchor, ArtKey, Note, Zone};
use crate::ui::layout::{Layout, SPEEDS};

/// The route: tiles, traffic, printed traffic dice and heading limits, and the plane. With
/// Tower Liaison, the segments a Comms die may clear are clickable.
pub(super) fn route(input: Input<'_>, layout: &impl Layout) -> BoardScene {
    let route = &input.view.route;
    let mut board = BoardScene::new(layout.route(route));
    for (index, segment) in route.segments.iter().enumerate() {
        let (art, label) = if index == route.runway() {
            (ArtKey::Runway, "RWY")
        } else {
            (ArtKey::RouteSegment, "")
        };
        let ahead = index.checked_sub(route.current);
        let pick = ahead.and_then(|ahead| {
            input.find(|step| matches!(step, Step::Ahead(n) if usize::from(*n) == ahead))
        });
        let hint = match (pick, ahead) {
            (Some(_), Some(ahead)) => format!("Clear one traffic token here ({ahead} ahead)."),
            _ => hints::segment(index == route.runway()),
        };
        board.elements.push(
            Element::new(art, label, Anchor::Segment(index))
                .hint(hint)
                .pick(pick),
        );
        if segment.traffic > 0 {
            board.elements.push(
                Element::new(
                    ArtKey::Traffic,
                    segment.traffic.to_string(),
                    Anchor::SegmentTraffic(index),
                )
                .hint(hints::traffic(segment.traffic)),
            );
        }
        if segment.traffic_dice > 0 {
            board.elements.push(
                Element::new(
                    ArtKey::TrafficDie,
                    format!("{} die", segment.traffic_dice),
                    Anchor::SegmentDice(index),
                )
                .hint(hints::traffic_dice(segment.traffic_dice)),
            );
        }
        if let Some(heading) = &segment.heading {
            let tilts: Vec<String> = heading.iter().map(|t| format!("{t:+}")).collect();
            board.elements.push(
                Element::new(
                    ArtKey::Heading,
                    tilts.join(" "),
                    Anchor::SegmentHeading(index),
                )
                .hint(hints::heading(&tilts)),
            );
        }
    }
    board.elements.push(
        Element::new(ArtKey::Plane, "", Anchor::PlaneSpot(route.current))
            .hint("The plane. Thrust moves it toward the runway."),
    );
    board
}

/// The descent: steps, who goes first, retry tokens still to collect, and weather.
pub(super) fn descent(view: &CockpitView, layout: &impl Layout) -> BoardScene {
    let descent = &view.descent;
    let mut board = BoardScene::new(layout.descent(descent));
    for (index, step) in descent.steps.iter().enumerate() {
        let art = if index == descent.ground() {
            ArtKey::Ground
        } else {
            ArtKey::DescentStep
        };
        let look = if index == descent.current {
            Look::Selected
        } else {
            Look::Idle
        };
        board.elements.push(
            Element::new(art, format!("{} ft", step.altitude), Anchor::Step(index))
                .look(look)
                .hint(hints::step(step, index == descent.ground())),
        );
        board.elements.push(
            Element::new(
                ArtKey::First(step.first),
                step.first.to_string(),
                Anchor::StepFirst(index),
            )
            .hint(format!("{} places first this round.", step.first)),
        );
        // A step's retry token is collected when the plane reaches it.
        if step.retry && index > descent.current {
            board.elements.push(
                Element::new(ArtKey::Retry, "R", Anchor::StepRetry(index))
                    .hint("A Retry token, collected when the plane reaches this step."),
            );
        }
        for (k, weather) in step.weather.iter().enumerate() {
            board.elements.push(
                Element::new(
                    ArtKey::Weather(*weather),
                    format!("{weather:?}"),
                    Anchor::StepWeather(index, k),
                )
                .hint(hints::weather(*weather)),
            );
        }
    }
    board
}

/// Stations whose slots have lights.
const fn has_lights(station: StationKind) -> bool {
    matches!(
        station,
        StationKind::Gear | StationKind::Flaps | StationKind::Brakes | StationKind::IcyRung
    )
}

/// The values a slot takes, short: "any", "4", "1/2".
fn values_label(slot: &Slot) -> String {
    let values: Vec<String> = slot.values.values().map(|v| v.to_string()).collect();
    if values.len() == 6 {
        "any".to_owned()
    } else {
        values.join("/")
    }
}

/// The panel: station plates, slots (clickable for a die or a trainee token), dice on them,
/// blockers and lights.
pub(super) fn panel(input: Input<'_>, layout: &impl Layout) -> BoardScene {
    let view = input.view;
    let mut board = BoardScene::new(layout.panel(&view.panel));
    let mut stations: Vec<StationKind> = Vec::new();
    for slot in &view.panel.slots {
        let station = slot.id.station;
        if !stations.contains(&station) {
            stations.push(station);
            board.elements.push(
                Element::new(
                    ArtKey::Station(station),
                    station.to_string(),
                    Anchor::Station(station),
                )
                .hint(hints::station(station)),
            );
        }
        let at = Anchor::Slot(slot.id);
        let seat = match slot.seat {
            SeatRule::Only(seat) => Some(seat),
            SeatRule::Either => None,
        };
        let disabled = slot.blocked || view.disabled(slot.id);
        let look = if disabled {
            Look::Disabled
        } else if input.steps.contains(&Step::Slot(slot.id)) {
            Look::Selected
        } else {
            Look::Idle
        };
        let id = slot.id;
        let values = values_label(slot);
        board.elements.push(
            Element::new(ArtKey::Slot(seat), values.clone(), at)
                .look(look)
                .hint(hints::slot(slot, &values, disabled))
                .pick(input.find(|step| *step == Step::Slot(id) || *step == Step::Token(id))),
        );
        if let Some(placed) = &slot.occupant {
            let look = if placed.live {
                Look::Idle
            } else {
                Look::Disabled
            };
            board.elements.push(
                Element::new(
                    ArtKey::Die(placed.seat, placed.value),
                    placed.value.to_string(),
                    at,
                )
                .look(look)
                .hint(format!(
                    "{}: {} placed a {}.",
                    slot.id, placed.seat, placed.value
                )),
            );
        }
        if slot.blocked {
            board.elements.push(
                Element::new(ArtKey::Blocker, "X", at)
                    .hint(format!("{}: blocked, it cannot be used.", slot.id)),
            );
        }
        if has_lights(station) {
            let state = if slot.deployed { "on" } else { "off" };
            board.elements.push(
                Element::new(ArtKey::Light(slot.deployed), "", Anchor::SlotLight(slot.id))
                    .hint(format!("{}: light {state}.", slot.id)),
            );
        }
    }
    board
}

/// The hand: each die picks (or, in a reroll, marks) itself.
pub(super) fn hand(input: Input<'_>, layout: &impl Layout) -> BoardScene {
    let view = input.view;
    let mut board = BoardScene::new(layout.hand(view.hand.len()));
    let rerolling = input.rerolling();
    for (n, die) in view.hand.iter().enumerate() {
        let value = die.value;
        let element = Element::new(
            ArtKey::Die(view.me, value),
            value.to_string(),
            Anchor::HandDie(n),
        );
        let element = if rerolling {
            let look = if input.marked.contains(&die.id) {
                Look::Selected
            } else {
                Look::Idle
            };
            element
                .look(look)
                .click(Click::Mark(die.id))
                .hint(format!("Your {value}: click to mark it for the reroll."))
        } else {
            let chosen = input
                .steps
                .iter()
                .any(|step| matches!(step, Step::Die(d) if d.id == die.id));
            let look = if chosen { Look::Selected } else { Look::Idle };
            // Dice of one value are a single choice: any of them makes it.
            let pick = input
                .find(|step| matches!(step, Step::Die(d) | Step::SetAside(d) if d.value == value));
            let hint = if pick.is_some() {
                format!("Your {value}: click to choose it.")
            } else {
                format!("Your {value}.")
            };
            element.look(look).hint(hint).pick(pick)
        };
        board.elements.push(element);
    }
    board
}

/// How far the horizon bar turns for `tilt`: a full limit is 45 degrees, beyond it 90.
fn horizon_turn(tilt: i8, max: i8) -> f32 {
    let max = f32::from(max.max(1));
    (f32::from(tilt) / max * 45.0).clamp(-90.0, 90.0)
}

/// Where `speed` falls against the drag thresholds.
const fn zone(speed: u8, low: u8, high: u8) -> Zone {
    if speed < low {
        Zone::Slow
    } else if speed <= high {
        Zone::Steady
    } else {
        Zone::Fast
    }
}

/// `count` token spots: the first `held` hold a token, the rest are empty.
fn tokens(
    art: ArtKey,
    label: &str,
    count: usize,
    held: u8,
    at: fn(usize) -> Anchor,
) -> Vec<Element> {
    (0..count)
        .map(|n| {
            let look = if n < usize::from(held) {
                Look::Idle
            } else {
                Look::Disabled
            };
            Element::new(art, label, at(n)).look(look)
        })
        .collect()
}

/// The tilt dial, the speed scale, the tokens (a held Retry token spends itself) and the notes.
pub(super) fn instruments(input: Input<'_>, layout: &impl Layout) -> BoardScene {
    let view = input.view;
    let tuning = &view.tuning;
    let focus = usize::from(tuning.focus_capacity);
    let retry = usize::from(tuning.retry_tokens);
    let mut board = BoardScene::new(layout.instruments(focus, retry));
    let note = |note: Note, text: String| Element::new(ArtKey::Readout, text, Anchor::Note(note));
    let tilt_hint = hints::tilt(view.tilt, tuning.max_tilt);
    board
        .elements
        .push(Element::new(ArtKey::TiltDial, "TILT", Anchor::TiltDial).hint(tilt_hint.clone()));
    let mut needle = Element::new(ArtKey::Needle, "", Anchor::TiltNeedle).hint(tilt_hint);
    needle.turn = horizon_turn(view.tilt, tuning.max_tilt);
    if view.tilt.abs() > tuning.max_tilt {
        needle.look = Look::Disabled;
    }
    board.elements.push(needle);
    board.elements.push(note(
        Note::Tilt,
        format!("Tilt {:+} (max \u{b1}{})", view.tilt, tuning.max_tilt),
    ));
    board.elements.push(note(
        Note::Drag,
        format!(
            "Speed: under {} stays, up to {} +1, more +2",
            view.low, view.high
        ),
    ));
    for speed in SPEEDS {
        let look = if view.final_speed == Some(speed) {
            Look::Selected
        } else {
            Look::Idle
        };
        let zone = zone(speed, view.low, view.high);
        board.elements.push(
            Element::new(
                ArtKey::SpeedCell(zone),
                speed.to_string(),
                Anchor::SpeedCell(speed),
            )
            .look(look)
            .hint(hints::speed(speed, zone)),
        );
    }
    board.elements.extend(
        tokens(
            ArtKey::Focus,
            "F",
            focus,
            view.focus_tokens,
            Anchor::FocusToken,
        )
        .into_iter()
        .map(|e| e.hint("Focus token: spend it to turn a die up or down when placing.")),
    );
    let retry_pick = input.find(|step| *step == Step::SpendRetry);
    board.elements.extend(
        tokens(ArtKey::Retry, "R", retry, view.retry, Anchor::RetryToken)
            .into_iter()
            .enumerate()
            .map(|(n, e)| {
                if n == 0 && retry_pick.is_some() {
                    e.hint("Retry token: click to spend it and reroll dice.")
                        .pick(retry_pick)
                } else {
                    e.hint("Retry token: spend it to reroll dice.")
                }
            }),
    );
    board.elements.extend(readouts(view));
    board
}

/// The text readouts under the tokens: round, brakes, supplies and the crew's dice.
fn readouts(view: &CockpitView) -> Vec<Element> {
    let note = |note: Note, text: String| Element::new(ArtKey::Readout, text, Anchor::Note(note));
    let mut out = Vec::new();
    let altitude = view.descent.step().map_or(0, |s| s.altitude);
    let last = if view.descent.is_final() {
        ", final"
    } else {
        ""
    };
    out.push(note(
        Note::Round,
        format!(
            "Round {}/{}, {altitude} ft{last}",
            view.round,
            view.descent.steps.len()
        ),
    ));
    let brakes = match view.final_speed {
        Some(speed) => format!("Speed {speed}, brakes {}", view.brake_rating),
        None => format!("Brakes {}", view.brake_rating),
    };
    out.push(note(Note::Brakes, brakes));
    out.push(note(
        Note::Supply,
        format!(
            "Traffic left {}, retry +{}",
            view.traffic_supply, view.retry_supply
        ),
    ));
    let partner = match view.partner_reserve {
        0 => String::new(),
        n => format!(" +{n}"),
    };
    let mine = match view.reserve {
        0 => String::new(),
        n => format!(", you +{n}"),
    };
    out.push(note(
        Note::Crew,
        format!(
            "{}: {} dice{partner}{mine}",
            view.me.partner(),
            view.partner_dice
        ),
    ));
    out
}
