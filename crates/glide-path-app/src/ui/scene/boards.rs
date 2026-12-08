//! Each board's elements.

use glide_path_rules::{
    CockpitView, Panel, RouteEvent, Seat, SeatRule, Segment, Slot, StationKind, Step, TrafficMarker,
};

use super::hints;
use super::{BoardScene, Click, Element, Input, Look};
use crate::ui::art::{Anchor, ArtKey, Board, Note, Zone};
use crate::ui::layout::{BoardLayout, Layout, SPEEDS};

/// The route: tiles, traffic, printed traffic dice, events and heading limits.
pub(super) fn route(input: Input<'_>, layout: &impl Layout, overview: bool) -> BoardScene {
    let route = &input.view.route;
    let mut board = BoardScene::new(if overview {
        layout.route_overview(route)
    } else {
        layout.route_for(route, &input.view.scenario_id)
    });
    let artwork = (!overview).then(|| layout.approach_for(route)).flatten();
    if !overview {
        add_header_and_track(&mut board, input.view, layout, artwork);
    }
    for (index, segment) in route.segments.iter().enumerate() {
        let art = if artwork.is_some() {
            ArtKey::RouteSpace
        } else if index == route.runway() {
            ArtKey::Runway
        } else {
            ArtKey::RouteSegment
        };
        let label = if overview {
            if index >= route.current {
                format!("+{}", index - route.current)
            } else {
                format!("-{}", route.current - index)
            }
        } else if index == route.runway() {
            "RWY".to_owned()
        } else {
            String::new()
        };
        let hint = route_hint(segment, index == route.runway(), artwork.is_some());
        board
            .elements
            .push(Element::new(art, label, Anchor::Segment(index)).hint(hint));
        for token in 0..usize::from(segment.traffic) {
            board.elements.push(
                Element::new(
                    match route.traffic_marker {
                        TrafficMarker::Airplane => ArtKey::Traffic,
                        TrafficMarker::Penguin => ArtKey::Penguin,
                    },
                    "",
                    Anchor::SegmentTrafficPiece(index, token),
                )
                .hint(hints::traffic(segment.traffic)),
            );
        }
        if artwork.is_none() && segment.traffic_dice > 0 {
            board.elements.push(
                Element::new(
                    ArtKey::TrafficDie,
                    format!("{} die", segment.traffic_dice),
                    Anchor::SegmentDice(index),
                )
                .hint(hints::traffic_dice(segment.traffic_dice)),
            );
        }
        if let Some(heading) = &segment.heading
            && artwork.is_none()
        {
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
        for (k, event) in segment
            .events
            .iter()
            .enumerate()
            .filter(|_| artwork.is_none())
        {
            let (label, hint) = match event {
                RouteEvent::Fault => ("FAULT", "Reveal a fault at the start of the round."),
                RouteEvent::RadioSilence => (
                    "MUTE",
                    "Skip the next briefing if this is the current segment.",
                ),
            };
            board.elements.push(
                Element::new(
                    ArtKey::RouteEvent(*event),
                    label,
                    Anchor::SegmentEvent(index, k),
                )
                .hint(hint),
            );
        }
    }
    board
}

fn add_header_and_track(
    board: &mut BoardScene,
    view: &CockpitView,
    layout: &impl Layout,
    artwork: Option<ArtKey>,
) {
    let (header, hint) = header_label(view);
    let (art, anchor) = layout
        .scenario_art(&view.scenario_id)
        .map_or((ArtKey::ScenarioHeader, Anchor::ScenarioHeader), |art| {
            (art, Anchor::ScenarioArtwork)
        });
    board
        .elements
        .push(Element::new(art, header, anchor).hint(hint));
    if let Some(art) = artwork {
        board
            .elements
            .push(Element::new(art, "", Anchor::ApproachArtwork).hint("Approach track."));
    }
}

fn route_hint(segment: &Segment, runway: bool, illustrated: bool) -> String {
    let mut hint = hints::segment(runway);
    if illustrated {
        if segment.traffic_dice > 0 {
            hint.push(' ');
            hint.push_str(&hints::traffic_dice(segment.traffic_dice));
        }
        if let Some(heading) = &segment.heading {
            let tilts: Vec<String> = heading.iter().map(|t| format!("{t:+}")).collect();
            hint.push(' ');
            hint.push_str(&hints::heading(&tilts));
        }
        for event in &segment.events {
            hint.push_str(match event {
                RouteEvent::Fault => " Reveal a fault at the start of the round.",
                RouteEvent::RadioSilence => {
                    " Skip the next briefing if this is the current segment."
                }
            });
        }
    }
    hint
}

fn header_label(view: &CockpitView) -> (String, String) {
    let modules = &view.modules;
    let mut names = Vec::new();
    if let Some(fuel) = &modules.fuel {
        names.push(if fuel.leak {
            ("FL", "Fuel Leak")
        } else {
            ("F", "Fuel")
        });
    }
    if modules.trainee.is_some() {
        names.push(("TR", "Trainee"));
    }
    if let Some(wind) = &modules.wind {
        names.push(if wind.reverse {
            ("HW", "Headwind")
        } else {
            ("W", "Wind")
        });
    }
    if modules.icy.is_some() {
        names.push(("ICE", "Icy Runway"));
    }
    if modules.faults.is_some() {
        names.push(("AL", "System Faults"));
    }
    if modules.radio_silence {
        names.push(("RS", "Radio Silence"));
    }
    if modules.timer.is_some() {
        names.push(("T", "Timer"));
    }
    if modules.engine_out {
        names.push(("EO", "Engine Out"));
    }
    if modules.stuck_gear {
        names.push(("SG", "Stuck Gear"));
    }
    if modules.late_clearance {
        names.push(("LC", "Late Clearance"));
    }
    let short = names.iter().map(|(short, _)| *short).collect::<Vec<_>>();
    let full = names.iter().map(|(_, full)| *full).collect::<Vec<_>>();
    let modules = if full.is_empty() {
        "No modules".to_owned()
    } else {
        full.join(", ")
    };
    let abilities = view.abilities.in_play.len();
    let label = format!(
        "{}\n{}  {}  {abilities}*",
        view.route.name,
        view.descent.name,
        short.join(" ")
    );
    let hint = format!(
        "{}; profile: {}; {modules}; {abilities} abilities.",
        view.route.name, view.descent.name
    );
    (label, hint)
}

/// The descent: steps, who goes first, retry tokens still to collect, and weather.
pub(super) fn descent(view: &CockpitView, layout: &impl Layout) -> BoardScene {
    let descent = &view.descent;
    let mut board = BoardScene::new(layout.descent(descent));
    let artwork = layout.altitude_art(descent);
    if let Some(art) = artwork {
        board
            .elements
            .push(Element::new(art, "", Anchor::AltitudeArtwork).hint("Altitude track."));
    }
    for (index, step) in descent.steps.iter().enumerate() {
        let art = if artwork.is_some() {
            ArtKey::RouteSpace
        } else if index == descent.ground() {
            ArtKey::Ground
        } else {
            ArtKey::DescentStep
        };
        let mut hint = hints::step(step, index == descent.ground());
        if artwork.is_some() {
            hint.push(' ');
            hint.push_str(&step.first.to_string());
            hint.push_str(" places first this round.");
            for weather in &step.weather {
                hint.push(' ');
                hint.push_str(hints::weather(*weather));
            }
        }
        board.elements.push(
            Element::new(
                art,
                if artwork.is_some() {
                    String::new()
                } else {
                    format!("{} ft", step.altitude)
                },
                Anchor::Step(index),
            )
            .hint(hint),
        );
        if artwork.is_none() {
            board.elements.push(
                Element::new(
                    ArtKey::First(step.first),
                    step.first.to_string(),
                    Anchor::StepFirst(index),
                )
                .hint(format!("{} places first this round.", step.first)),
            );
        }
        // A step's retry token is collected when the plane reaches it.
        if step.retry {
            board.elements.push(
                Element::new(ArtKey::Retry, "R", Anchor::StepRetry(index))
                    .hint("A Retry token, collected when the plane reaches this step."),
            );
        }
        for (k, weather) in step
            .weather
            .iter()
            .enumerate()
            .filter(|_| artwork.is_none())
        {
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

fn placed_piece(slot: &Slot, at: Anchor) -> Option<Element> {
    let placed = slot.occupant?;
    let (art, kind) = if placed.trainee_token {
        (ArtKey::TraineeToken(placed.value), "trainee token")
    } else if placed.traffic_die {
        (ArtKey::TrafficFace(placed.value), "Traffic die")
    } else {
        (ArtKey::Die(placed.seat, placed.value), "die")
    };
    let look = if placed.live {
        Look::Idle
    } else {
        Look::Disabled
    };
    Some(
        Element::new(art, placed.value.to_string(), at)
            .look(look)
            .hint(if placed.traffic_die {
                format!(
                    "{}: the First Officer placed a {} {kind}.",
                    slot.id, placed.value
                )
            } else {
                format!(
                    "{}: {} placed a {} {kind}.",
                    slot.id, placed.seat, placed.value
                )
            }),
    )
}

/// The panel: station plates, slots (clickable for a die or a trainee token), dice on them,
/// blockers and lights.
pub(super) fn panel(input: Input<'_>, layout: &impl Layout, panel: &Panel) -> BoardScene {
    panel_elements(input, BoardScene::new(layout.panel(panel)), panel, false)
}

fn panel_elements(
    input: Input<'_>,
    mut board: BoardScene,
    panel: &Panel,
    main: bool,
) -> BoardScene {
    let view = input.view;
    let mut stations: Vec<StationKind> = Vec::new();
    for slot in &panel.slots {
        let station = slot.id.station;
        if !main && !stations.contains(&station) {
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
        let id = slot.id;
        let pick = input.find(|step| *step == Step::Slot(id) || *step == Step::Token(id));
        let look = if input.steps.contains(&Step::Slot(slot.id)) {
            Look::Selected
        } else if disabled && pick.is_none() {
            Look::Disabled
        } else {
            Look::Idle
        };
        let values = values_label(slot);
        let illustrated = board.layout.artwork.is_some();
        board.elements.push(
            Element::new(
                if illustrated {
                    ArtKey::RouteSpace
                } else if main {
                    ArtKey::MainSlot(seat)
                } else {
                    ArtKey::Slot(seat)
                },
                if illustrated {
                    String::new()
                } else {
                    values.clone()
                },
                at,
            )
            .look(look)
            .hint(hints::slot(slot, &values, disabled))
            .pick(pick),
        );
        if disabled {
            let (art, hint) = if slot.blocked {
                (
                    if board.layout.board == Board::Fuel {
                        ArtKey::FuelLeakMarker
                    } else {
                        ArtKey::Blocker
                    },
                    format!("{}: blocked, it cannot be used.", slot.id),
                )
            } else {
                (
                    ArtKey::Blocker,
                    format!("{}: an active fault suppresses its effect.", slot.id),
                )
            };
            board.elements.push(Element::new(art, "X", at).hint(hint));
        }
        if let Some(piece) = placed_piece(slot, at) {
            board.elements.push(piece);
        }
        if has_lights(station) && board.layout.board != Board::Icy {
            slot_lights(&mut board, slot, main, illustrated);
        }
    }
    board
}

fn slot_lights(board: &mut BoardScene, slot: &Slot, main: bool, illustrated: bool) {
    let state = if slot.deployed { "on" } else { "off" };
    if !illustrated {
        board.elements.push(
            Element::new(
                if main {
                    ArtKey::MainLight(slot.deployed)
                } else {
                    ArtKey::Light(slot.deployed)
                },
                "",
                Anchor::SlotLight(slot.id),
            )
            .hint(format!("{}: light {state}.", slot.id)),
        );
    }
    if main {
        board.elements.push(
            Element::new(
                ArtKey::Switch,
                "",
                Anchor::SlotSwitch(slot.id, slot.deployed),
            )
            .hint(format!("{}: light {state}.", slot.id)),
        );
    }
}

/// Illustrated module with its interactive spaces and live pieces.
pub(super) fn module_board(input: Input<'_>, layout: BoardLayout, panel: &Panel) -> BoardScene {
    let view = input.view;
    let kind = layout.board;
    let mut board = BoardScene::new(layout);
    if kind == Board::Wind
        && view.modules.wind.as_ref().is_some_and(|wind| wind.reverse)
        && let Some(plate) = board.elements.first_mut()
    {
        plate.turn = 180.0;
    }
    if kind == Board::Faults
        && let Some(faults) = &view.modules.faults
    {
        for (n, fault) in faults.active.iter().enumerate() {
            board.elements.push(
                Element::new(
                    ArtKey::Fault(Some(*fault)),
                    fault.name(),
                    Anchor::ModuleCell(glide_path_rules::ModuleTag::SystemFaults, n),
                )
                .hint(fault.to_string()),
            );
        }
        for n in faults.active.len()..faults.active.len() + faults.hidden.len() {
            board.elements.push(
                Element::new(
                    ArtKey::Fault(None),
                    "?",
                    Anchor::ModuleCell(glide_path_rules::ModuleTag::SystemFaults, n),
                )
                .hint("A face-down fault, revealed during the flight."),
            );
        }
    }
    board = panel_elements(input, board, panel, true);
    match kind {
        Board::Fuel => {
            if let Some(fuel) = &view.modules.fuel {
                let mut marker =
                    Element::new(ArtKey::FuelMarker, fuel.level_label(), Anchor::FuelMarker).hint(
                        format!("Fuel: {}. X means the flight is lost.", fuel.level_label()),
                    );
                marker.turn = board.layout.turn(Anchor::FuelMarker);
                board.elements.push(marker);
            }
        }
        Board::Trainee => {
            if let Some(trainee) = &view.modules.trainee {
                for (n, value) in trainee.row.iter().enumerate() {
                    board.elements.push(
                        Element::new(
                            ArtKey::TraineeToken(*value),
                            value.to_string(),
                            Anchor::ModuleCell(
                                glide_path_rules::ModuleTag::Trainee,
                                trainee.taken_left + n,
                            ),
                        )
                        .hint(format!(
                            "Trainee token {value}; each pilot takes from their end."
                        )),
                    );
                }
            }
        }
        Board::Icy => {
            let mut marker =
                Element::new(ArtKey::BrakeMarker, "", Anchor::BrakeMarker).hint(format!(
                    "Icy brakes: {} rungs completed.",
                    view.modules.icy.as_ref().map_or(0, |icy| icy.completed)
                ));
            marker.turn = board.layout.turn(Anchor::BrakeMarker);
            board.elements.push(marker);
        }
        Board::Wind => {
            if let Some(wind) = &view.modules.wind {
                let mut plane = Element::new(ArtKey::WindPlane, "", Anchor::WindPlane)
                    .hint(format!("Wind: {:+} to speed.", wind.modifier()));
                plane.turn = f32::from(u16::try_from(wind.position).unwrap_or(0))
                    * crate::ui::layout::wind_step();
                board.elements.push(plane);
            }
        }
        _ => {}
    }
    board
}

/// Common controls drawn over the combined artwork, with modules kept on their own panel.
pub(super) fn main(input: Input<'_>, layout: BoardLayout, panel: &Panel) -> BoardScene {
    let view = input.view;
    let mut board = panel_elements(input, BoardScene::new(layout), panel, true);
    // Icy Brakes replaces the ordinary brake spaces; cover their printed lights and values.
    for slot in Panel::base().station(StationKind::Brakes) {
        if panel.slot(slot.id).is_none() {
            board.elements.push(
                Element::new(
                    ArtKey::MainSlot(Some(Seat::Captain)),
                    "X",
                    Anchor::Slot(slot.id),
                )
                .look(Look::Disabled)
                .hint("Ordinary brakes are replaced by Icy Brakes."),
            );
            let (cover, at) = if board.layout.artwork.is_some() {
                (ArtKey::BrakeCover, Anchor::BrakeCover(slot.id.index))
            } else {
                (ArtKey::MainLight(false), Anchor::SlotLight(slot.id))
            };
            board.elements.push(
                Element::new(cover, "", at).hint("Ordinary brakes are replaced by Icy Brakes."),
            );
            board.elements.push(
                Element::new(ArtKey::Switch, "", Anchor::SlotSwitch(slot.id, false))
                    .hint("Ordinary brakes are replaced by Icy Brakes."),
            );
        }
    }
    let mut axis = Element::new(ArtKey::Axis, "", Anchor::Axis)
        .hint(hints::tilt(view.tilt, view.tuning.max_tilt));
    axis.turn = horizon_turn(view.tilt, board.layout.axis_step);
    board.elements.push(axis);
    let mut low = Element::new(ArtKey::DragMarker(Seat::Captain), "", Anchor::LowMarker)
        .hint(format!("Low drag threshold: {}.", view.low));
    low.turn = board.layout.turn(Anchor::LowMarker);
    board.elements.push(low);
    let mut high = Element::new(
        ArtKey::DragMarker(Seat::FirstOfficer),
        "",
        Anchor::HighMarker,
    )
    .hint(format!("High drag threshold: {}.", view.high));
    high.turn = board.layout.turn(Anchor::HighMarker);
    board.elements.push(high);
    let mut brake = Element::new(ArtKey::BrakeMarker, "", Anchor::BrakeMarker)
        .hint(format!("Brake rating: {}.", view.brake_rating));
    brake.turn = board.layout.turn(Anchor::BrakeMarker);
    board.elements.push(brake);
    for n in 0..usize::from(view.focus_tokens) {
        let token = Element::new(ArtKey::Focus, "F", Anchor::FocusToken(n))
            .hint(format!("{} Focus tokens held.", view.focus_tokens));
        board.elements.push(if input.can_focus() {
            token
                .hint("Click to use Focus and choose an adjustment.")
                .click(Click::Focus)
        } else {
            token
        });
    }
    let retry_pick = input.find(|step| *step == Step::SpendRetry);
    for n in 0..usize::from(view.retry) {
        board.elements.push(
            Element::new(ArtKey::Retry, "R", Anchor::RetryToken(n))
                .hint(format!(
                    "{} Retry tokens held; click to reroll when offered.",
                    view.retry
                ))
                .pick(retry_pick),
        );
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
            let pick = input.find(|step| matches!(step, Step::Die(d) if d.value == value));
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

/// Each tilt position advances by the skin's authored angular step.
fn horizon_turn(tilt: i8, step: f32) -> f32 {
    f32::from(tilt) * step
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
    needle.turn = horizon_turn(view.tilt, board.layout.axis_step);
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
        .enumerate()
        .map(|(n, e)| {
            if n < usize::from(view.focus_tokens) && input.can_focus() {
                e.hint("Click to use Focus and choose an adjustment.")
                    .click(Click::Focus)
            } else {
                e.hint("Focus token: spend it to turn a die up or down when placing.")
            }
        }),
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
