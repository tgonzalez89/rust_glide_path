use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;

use glide_path_rules::{
    AbilityId, Action, Catalogue, CockpitView, DieId, GlidePath, ModuleTag, Seat, SlotId,
    StationKind, Step,
};
use tabletop_core::choice::{ActionTree, Choice, all_actions};
use tabletop_core::{Engine, Status};

use super::{BoardScene, Click, Element, Input, Look, Prompt, Scene, build};
use crate::ui::art::{Anchor, ArtKey, Board, Note, Zone};
use crate::ui::layout::{
    CodeLayout, TRACK_DESCENT_X, TRACK_PREVIEW_HEIGHT, TRACK_ROUTE_X, track_left,
};
use crate::ui::skin::{Skin, SkinLayout};

const CPT: Seat = Seat::Captain;
const FO: Seat = Seat::FirstOfficer;

fn engine(id: &str) -> Result<Engine<GlidePath>, String> {
    let catalogue = Catalogue::bundled().map_err(|e| e.to_string())?;
    let scenario = catalogue.scenario(id).map_err(|e| e.to_string())?;
    Ok(Engine::<GlidePath>::new(scenario, 3)
        .map_err(|e| e.to_string())?
        .0)
}

/// Past the Briefing: both pilots ready.
fn placing(id: &str) -> Result<Engine<GlidePath>, String> {
    let mut engine = engine(id)?;
    for seat in [CPT, FO] {
        engine
            .submit(seat, Action::Ready, Duration::ZERO)
            .map_err(|e| e.to_string())?;
    }
    Ok(engine)
}

fn scene_with(
    view: &CockpitView,
    choices: &[Choice<Step, Action>],
    steps: &[Step],
    marked: &[DieId],
) -> Scene {
    build(
        Input {
            view,
            choices,
            steps,
            marked,
        },
        &CodeLayout,
    )
}

fn scene_for(view: &CockpitView, steps: &[Step]) -> Scene {
    scene_with(view, &view.options(steps), steps, &[])
}

fn main_scene(view: &CockpitView, steps: &[Step]) -> Result<Scene, String> {
    let skin = Skin::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("assets"))?;
    let options = view.options(steps);
    Ok(build(
        Input {
            view,
            choices: &options,
            steps,
            marked: &[],
        },
        &SkinLayout(&skin),
    ))
}

/// Choices whose actions do not matter to the scene.
fn choices(steps: impl IntoIterator<Item = Step>) -> Vec<Choice<Step, Action>> {
    steps
        .into_iter()
        .map(|step| Choice::Done(step, Action::Ready))
        .collect()
}

fn count(board: &BoardScene, want: impl Fn(&Element) -> bool) -> usize {
    board.elements.iter().filter(|e| want(e)).count()
}

fn element(board: &BoardScene, at: Anchor) -> Result<&Element, String> {
    board
        .elements
        .iter()
        .find(|e| e.at == at)
        .ok_or_else(|| format!("nothing at {at:?}"))
}

#[test]
fn every_element_sits_on_an_anchor_of_its_board() -> Result<(), String> {
    for id in ["S00", "S06", "S11", "S12", "S13"] {
        let view = placing(id)?.view(CPT);
        let scene = scene_for(&view, &[]);
        for board in scene.boards() {
            for element in &board.elements {
                assert!(board.rect(element).is_some(), "{id}: {element:?}");
            }
        }
    }
    Ok(())
}

#[test]
fn the_route_shows_individual_traffic_without_a_position_plane() -> Result<(), String> {
    let mut view = engine("S00")?.view(CPT);
    view.route.segments.first_mut().ok_or("no segment")?.traffic = 3;
    let scene = scene_for(&view, &[]);
    let traffic: usize = view
        .route
        .segments
        .iter()
        .map(|s| usize::from(s.traffic))
        .sum();
    for route in [&scene.route, &scene.route_overview] {
        assert_eq!(count(route, |e| e.art == ArtKey::Plane), 0);
        assert_eq!(count(route, |e| e.art == ArtKey::Runway), 1);
        assert_eq!(count(route, |e| e.art == ArtKey::Traffic), traffic);
        for token in 0..3 {
            assert_eq!(
                element(route, Anchor::SegmentTrafficPiece(0, token))?.art,
                ArtKey::Traffic
            );
        }
    }
    Ok(())
}

#[test]
fn illustrated_track_and_header_slide_together_with_live_traffic() -> Result<(), String> {
    let mut view = engine("ART-S3-01")?.view(CPT);
    let before = main_scene(&view, &[])?;
    assert_eq!(
        element(&before.route, Anchor::ScenarioArtwork)?.art,
        ArtKey::ScenarioArtwork(3, 1)
    );
    assert_eq!(
        element(&before.route, Anchor::ApproachArtwork)?.art,
        ArtKey::ApproachTrack(3, 1)
    );
    assert_eq!(count(&before.route, |e| e.art == ArtKey::TrafficDie), 0);
    assert_eq!(count(&before.route, |e| e.art == ArtKey::Heading), 0);
    assert_eq!(
        count(&before.route, |e| matches!(e.art, ArtKey::RouteEvent(_))),
        0
    );
    assert!(
        count(&before.route_overview, |e| matches!(
            e.art,
            ArtKey::RouteEvent(_)
        )) > 0
    );
    let original_traffic = count(&before.route, |e| e.art == ArtKey::Traffic);
    view.route.segments.first_mut().ok_or("no segment")?.traffic += 1;
    view.route.current = 1;
    let after = main_scene(&view, &[])?;
    assert_eq!(
        count(&after.route, |e| e.art == ArtKey::Traffic),
        original_traffic + 1
    );
    let before_top = before.track_top(Board::Route).ok_or("route top")?;
    let after_top = after.track_top(Board::Route).ok_or("route top")?;
    for anchor in [Anchor::ScenarioArtwork, Anchor::ApproachArtwork] {
        let before_y = before.route.layout.get(anchor).ok_or("anchor")?.y + before_top;
        let after_y = after.route.layout.get(anchor).ok_or("anchor")?.y + after_top;
        assert!((after_y - before_y - 76.0).abs() < 0.01);
    }
    let header = before
        .route
        .layout
        .get(Anchor::ScenarioArtwork)
        .ok_or("header")?;
    let track = before
        .route
        .layout
        .get(Anchor::ApproachArtwork)
        .ok_or("track")?;
    assert!((header.y + header.h - track.y).abs() < 0.01);
    let rows = u16::try_from(view.route.segments.len()).map_err(|e| e.to_string())?;
    let source_height = 96.0 * f32::from(rows) + 15.0;
    for (index, _) in view.route.segments.iter().enumerate() {
        let row = view.route.segments.len() - 1 - index;
        let tile = before
            .route
            .layout
            .get(Anchor::Segment(index))
            .ok_or("tile")?;
        let row = u16::try_from(row).map_err(|e| e.to_string())?;
        let image_row = track.y + (5.0 + 96.0 * f32::from(row)) * track.h / source_height;
        assert!((image_row - tile.y).abs() < 0.01);
    }
    Ok(())
}

#[test]
fn artwork_and_generated_fallbacks_are_selected_independently() -> Result<(), String> {
    let mut view = engine("ART-S1-01")?.view(CPT);
    view.scenario_id = "custom".to_owned();
    let scene = main_scene(&view, &[])?;
    assert_eq!(
        element(&scene.route, Anchor::ScenarioHeader)?.art,
        ArtKey::ScenarioHeader
    );
    assert_eq!(
        element(&scene.route, Anchor::ApproachArtwork)?.art,
        ArtKey::ApproachTrack(1, 1)
    );
    view.scenario_id = "ART-S1-01".to_owned();
    view.route.id = "custom".to_owned();
    let scene = main_scene(&view, &[])?;
    assert_eq!(
        element(&scene.route, Anchor::ScenarioArtwork)?.art,
        ArtKey::ScenarioArtwork(1, 1)
    );
    assert!(scene.route.elements.iter().any(|e| e.art == ArtKey::Runway));
    let fallback = scene_for(&view, &[]);
    let header = element(&fallback.route, Anchor::ScenarioHeader)?;
    assert!(header.label.contains(&view.route.name));
    assert!(header.label.contains(&view.descent.name));
    assert!(
        fallback
            .route
            .elements
            .iter()
            .any(|e| e.art == ArtKey::Runway)
    );
    Ok(())
}

#[test]
fn the_briefing_offers_ready_without_highlighting_the_current_step() -> Result<(), String> {
    let view = engine("S00")?.view(CPT);
    let scene = scene_for(&view, &[]);
    assert_eq!(count(&scene.hand, |e| e.click.is_some()), 0);
    assert_eq!(scene.prompts.len(), 1);
    assert_eq!(
        scene.prompts.first().map(|p| p.label.as_str()),
        Some("Ready")
    );
    assert!(scene.guide.contains("Ready"), "{}", scene.guide);
    assert_eq!(
        element(&scene.descent, Anchor::Step(view.descent.current))?.look,
        Look::Idle
    );
    Ok(())
}

#[test]
fn a_picked_die_lights_up_the_slots_it_fits() -> Result<(), String> {
    let view = placing("S00")?.view(CPT);
    let scene = scene_for(&view, &[]);
    // Every die in hand is a choice.
    assert_eq!(count(&scene.hand, |e| e.click.is_some()), view.hand.len());
    assert_eq!(count(&scene.panel, |e| e.click.is_some()), 0);
    let die = *view.hand.first().ok_or("no dice")?;
    let steps = [Step::Die(die)];
    let scene = scene_for(&view, &steps);
    let slots = view
        .options(&steps)
        .iter()
        .filter(|c| matches!(c.step(), Step::Slot(_)))
        .count();
    assert_ne!(slots, 0);
    assert_eq!(count(&scene.panel, |e| e.look == Look::Playable), slots);
    assert_eq!(count(&scene.hand, |e| e.look == Look::Selected), 1);
    assert_eq!(scene.prompts, Vec::<Prompt>::new());
    Ok(())
}

#[test]
fn main_board_tracks_live_state_and_places_core_controls() -> Result<(), String> {
    let mut view = placing("S00")?.view(CPT);
    let initial = main_scene(&view, &[])?;
    let main = initial.main.as_ref().ok_or("no main board")?;
    for window in [Anchor::ApproachWindow, Anchor::DescentWindow] {
        assert_eq!(
            main.layout.get(window),
            initial.track_frame.layout.get(window)
        );
    }
    assert_eq!(initial.panel.elements.len(), 1);
    for slot in &view.panel.slots {
        let spot = element(main, Anchor::Slot(slot.id))?;
        assert!(matches!(spot.art, ArtKey::MainSlot(_)));
        assert!(
            main.rect(spot)
                .ok_or("slot rect")?
                .inside(&main.layout.get(Anchor::Board).ok_or("board rect")?)
        );
    }
    let flap = SlotId::new(StationKind::Flaps, 2);
    assert_eq!(element(main, Anchor::Slot(flap))?.label, "3/4");
    let gear = SlotId::new(StationKind::Gear, 0);
    let before = main.layout.get(Anchor::LowMarker).ok_or("low marker")?;
    let off = main
        .layout
        .get(Anchor::SlotSwitch(gear, false))
        .ok_or("off switch")?;
    view.panel
        .slots
        .iter_mut()
        .find(|s| s.id == gear)
        .ok_or("gear")?
        .deployed = true;
    view.low += 1;
    view.high += 1;
    view.brake_rating = 4;
    view.tilt = 1;
    view.focus_tokens = 2;
    view.retry = 1;
    let changed = main_scene(&view, &[])?;
    let main = changed.main.as_ref().ok_or("no main board")?;
    assert_eq!(
        element(main, Anchor::SlotLight(gear))?.art,
        ArtKey::MainLight(true)
    );
    let on = main
        .layout
        .get(Anchor::SlotSwitch(gear, true))
        .ok_or("on switch")?;
    assert!(on.x < off.x);
    assert_ne!(
        before,
        main.layout.get(Anchor::LowMarker).ok_or("low marker")?
    );
    assert_ne!(
        initial
            .main
            .as_ref()
            .and_then(|b| b.layout.get(Anchor::HighMarker)),
        main.layout.get(Anchor::HighMarker)
    );
    assert_ne!(
        initial
            .main
            .as_ref()
            .and_then(|b| b.layout.get(Anchor::BrakeMarker)),
        main.layout.get(Anchor::BrakeMarker)
    );
    assert!(element(main, Anchor::Axis)?.turn > 0.0);
    assert!(
        crate::ui::motion::changes(&initial, &changed)
            .arrive
            .iter()
            .any(|(board, _, motion)| *board == Board::Main
                && matches!(motion, crate::ui::motion::Motion::Turn { .. }))
    );
    assert_eq!(count(main, |e| e.art == ArtKey::Focus), 2);
    assert_eq!(count(main, |e| e.art == ArtKey::Retry), 1);
    view.focus_tokens = 1;
    view.retry = 0;
    let spent = main_scene(&view, &[])?;
    let main = spent.main.as_ref().ok_or("no main board")?;
    assert_eq!(count(main, |e| e.art == ArtKey::Focus), 1);
    assert_eq!(count(main, |e| e.art == ArtKey::Retry), 0);
    Ok(())
}

#[test]
fn main_board_fits_large_token_supplies() -> Result<(), String> {
    let mut view = placing("S00")?.view(CPT);
    view.focus_tokens = 7;
    view.retry = 8;
    let many = main_scene(&view, &[])?;
    let main = many.main.as_ref().ok_or("no main board")?;
    for (count, anchor) in [
        (7, Anchor::FocusToken as fn(usize) -> Anchor),
        (8, Anchor::RetryToken as fn(usize) -> Anchor),
    ] {
        let rects = (0..count)
            .map(|n| main.layout.get(anchor(n)).ok_or("token rect"))
            .collect::<Result<Vec<_>, _>>()?;
        for (index, rect) in rects.iter().enumerate() {
            assert!(rect.inside(&main.layout.get(Anchor::Board).ok_or("board rect")?));
            assert!(
                rects
                    .iter()
                    .skip(index + 1)
                    .all(|other| !rect.overlaps(other))
            );
        }
    }
    Ok(())
}

#[test]
fn main_board_keeps_both_pilots_choices_and_module_slots_reachable() -> Result<(), String> {
    for id in [
        "S00",
        &scenario_with(ModuleTag::IcyRunway)?,
        &scenario_with(ModuleTag::Fuel)?,
    ] {
        let game = placing(id)?;
        for seat in [CPT, FO] {
            let view = game.view(seat);
            let Some(die) = view.hand.first() else {
                continue;
            };
            let steps = [Step::Die(*die)];
            let options = view.options(&steps);
            let scene = main_scene(&view, &steps)?;
            let main = scene.main.as_ref().ok_or("no main board")?;
            for (index, choice) in options.iter().enumerate() {
                if let Step::Slot(slot) | Step::Token(slot) = choice.step() {
                    assert!(
                        scene
                            .boards()
                            .iter()
                            .any(|board| board.elements.iter().any(|element| {
                                element.at == Anchor::Slot(*slot)
                                    && element.click == Some(Click::Pick(index))
                            })),
                        "{id} {seat}: {slot}"
                    );
                }
            }
            for board in scene.boards() {
                for piece in &board.elements {
                    assert!(board.rect(piece).is_some(), "{id} {seat}: {piece:?}");
                }
            }
            if id != "S00" && view.panel.station(StationKind::IcyRung).next().is_some() {
                let brake = SlotId::new(StationKind::Brakes, 0);
                assert_eq!(element(main, Anchor::Slot(brake))?.look, Look::Disabled);
                assert!(
                    element(
                        scene.module_board(Board::Icy).ok_or("no icy board")?,
                        Anchor::Slot(SlotId::new(StationKind::IcyRung, 0))
                    )
                    .is_ok()
                );
            }
        }
    }
    Ok(())
}

#[test]
fn placed_trainee_tokens_are_not_drawn_as_dice() -> Result<(), String> {
    let mut view = placing(&scenario_with(ModuleTag::Trainee)?)?.view(CPT);
    let slot = SlotId::new(StationKind::Attitude, 0);
    let target = view
        .panel
        .slots
        .iter_mut()
        .find(|target| target.id == slot)
        .ok_or("no attitude slot")?;
    let mut piece = glide_path_rules::Placed::new(CPT, 4);
    piece.trainee_token = true;
    target.occupant = Some(piece);
    for scene in [scene_for(&view, &[]), main_scene(&view, &[])?] {
        let board = scene.main.as_ref().unwrap_or(&scene.panel);
        assert!(
            board
                .elements
                .iter()
                .any(|e| { e.at == Anchor::Slot(slot) && e.art == ArtKey::TraineeToken(4) })
        );
        assert!(
            !board
                .elements
                .iter()
                .any(|e| { e.at == Anchor::Slot(slot) && matches!(e.art, ArtKey::Die(..)) })
        );
    }
    Ok(())
}

#[test]
fn current_track_spaces_stay_in_the_openings_as_the_tracks_advance() -> Result<(), String> {
    let mut view = engine("S00")?.view(CPT);
    let initial = scene_for(&view, &[]);
    let mut previous_route_top = initial.track_top(Board::Route).ok_or("route top")?;
    let mut previous_descent_top = initial.track_top(Board::Descent).ok_or("descent top")?;
    for index in 0..view.descent.steps.len().min(view.route.segments.len()) {
        view.route.current = index;
        view.descent.current = index;
        let scene = scene_for(&view, &[]);
        for (board, layout, anchor, window, x) in [
            (
                Board::Route,
                &scene.route.layout,
                Anchor::Segment(index),
                Anchor::ApproachWindow,
                TRACK_ROUTE_X,
            ),
            (
                Board::Descent,
                &scene.descent.layout,
                Anchor::Step(index),
                Anchor::DescentWindow,
                TRACK_DESCENT_X,
            ),
        ] {
            let top = scene.track_top(board).ok_or("track top")?;
            let cell = layout.get(anchor).ok_or("current cell")?;
            let opening = scene.track_frame.layout.get(window).ok_or("opening")?;
            assert!((top + cell.y - (TRACK_PREVIEW_HEIGHT + opening.y)).abs() < 0.01);
            assert!((track_left(x) + cell.x - opening.x).abs() < 0.01);
            assert_eq!((cell.w, cell.h), (opening.w, opening.h));
        }
        let route_top = scene.track_top(Board::Route).ok_or("route top")?;
        let descent_top = scene.track_top(Board::Descent).ok_or("descent top")?;
        if index > 0 {
            assert!((route_top - previous_route_top - 76.0).abs() < 0.01);
            assert!((descent_top - previous_descent_top - 76.0).abs() < 0.01);
        }
        previous_route_top = route_top;
        previous_descent_top = descent_top;
    }
    Ok(())
}

#[test]
fn traffic_and_track_details_fit_without_overlapping() -> Result<(), String> {
    use glide_path_rules::RouteEvent;
    let mut view = engine("S00")?.view(CPT);
    let segment = view.route.segments.first_mut().ok_or("no segment")?;
    segment.traffic = 6;
    segment.traffic_dice = 1;
    segment.heading = Some(vec![-1, 0, 1]);
    segment.events = vec![RouteEvent::Fault, RouteEvent::RadioSilence];
    let scene = scene_for(&view, &[]);
    for board in [&scene.route, &scene.route_overview] {
        let tile = board.layout.get(Anchor::Segment(0)).ok_or("tile")?;
        let anchors = (0..6)
            .map(|k| Anchor::SegmentTrafficPiece(0, k))
            .chain([Anchor::SegmentDice(0), Anchor::SegmentHeading(0)])
            .chain((0..2).map(|k| Anchor::SegmentEvent(0, k)));
        let rects: Vec<_> = anchors
            .map(|anchor| board.layout.get(anchor).ok_or("detail anchor"))
            .collect::<Result<_, _>>()?;
        for (index, rect) in rects.iter().enumerate() {
            assert!(rect.inside(&tile), "{rect:?} outside {tile:?}");
            for other in rects.iter().skip(index + 1) {
                assert!(!rect.overlaps(other), "{rect:?} overlaps {other:?}");
            }
        }
    }
    Ok(())
}

#[test]
fn route_overview_keeps_distant_traffic_and_events_visible() -> Result<(), String> {
    use glide_path_rules::RouteEvent;
    let mut view = engine("S00")?.view(CPT);
    let index = 5;
    let segment = view
        .route
        .segments
        .get_mut(index)
        .ok_or("no distant segment")?;
    segment.traffic = 2;
    segment.traffic_dice = 1;
    segment.heading = Some(vec![-1, 0, 1]);
    segment.events = vec![RouteEvent::Fault, RouteEvent::RadioSilence];
    let scene = scene_for(&view, &[]);
    let overview = &scene.route_overview;
    assert_eq!(element(overview, Anchor::Segment(index))?.click, None);
    assert_eq!(
        element(overview, Anchor::SegmentTrafficPiece(index, 1))?.art,
        ArtKey::Traffic
    );
    assert_eq!(
        element(overview, Anchor::SegmentDice(index))?.art,
        ArtKey::TrafficDie
    );
    assert_eq!(
        element(overview, Anchor::SegmentHeading(index))?.art,
        ArtKey::Heading
    );
    for (k, event) in [RouteEvent::Fault, RouteEvent::RadioSilence]
        .into_iter()
        .enumerate()
    {
        assert_eq!(
            element(overview, Anchor::SegmentEvent(index, k))?.art,
            ArtKey::RouteEvent(event)
        );
    }
    assert!(
        scene
            .prompts
            .iter()
            .any(|prompt| prompt.click == Click::Pick(0) && !prompt.fallback)
    );
    Ok(())
}
#[test]
fn focus_is_offered_as_the_value_placed() -> Result<(), String> {
    let mut view = placing("S00")?.view(CPT);
    view.focus_tokens = 1;
    let die = *view.hand.first().ok_or("no dice")?;
    let slot = view
        .options(&[Step::Die(die)])
        .iter()
        .find_map(|c| match c.step() {
            Step::Slot(slot) => Some(*slot),
            _ => None,
        })
        .ok_or("no slot")?;
    let steps = [Step::Die(die), Step::Slot(slot)];
    let scene = scene_for(&view, &steps);
    assert_ne!(scene.prompts, Vec::<Prompt>::new());
    assert!(
        scene
            .prompts
            .iter()
            .all(|p| !p.fallback && p.label.starts_with("Place as"))
    );
    let plain = format!("Place as {} (no Focus)", die.value);
    assert!(
        scene.prompts.iter().any(|p| p.label == plain),
        "{:?}",
        scene.prompts
    );
    assert_eq!(
        element(&scene.panel, Anchor::Slot(slot))?.look,
        Look::Selected
    );
    Ok(())
}

#[test]
fn a_reroll_marks_dice_then_confirms() -> Result<(), String> {
    let view = placing("S00")?.view(CPT);
    let first = view.hand.first().ok_or("no dice")?.id;
    let options = choices([Step::Reroll(Vec::new()), Step::Reroll(vec![first])]);
    let none = scene_with(&view, &options, &[], &[]);
    assert_eq!(
        count(&none.hand, |e| e.look == Look::Playable),
        view.hand.len()
    );
    assert!(matches!(
        element(&none.hand, Anchor::HandDie(0))?.click,
        Some(Click::Mark(id)) if id == first
    ));
    let labels: Vec<&str> = none.prompts.iter().map(|p| p.label.as_str()).collect();
    assert_eq!(labels, ["Keep all dice"]);
    let one = scene_with(&view, &options, &[], &[first]);
    assert_eq!(element(&one.hand, Anchor::HandDie(0))?.look, Look::Selected);
    let confirm = one.prompts.first().ok_or("no confirm")?;
    assert_eq!(confirm.label, "Reroll the 1 marked");
    assert_eq!(confirm.click, Click::Pick(1));
    // Marking a set no choice allows offers no confirm.
    let all: Vec<DieId> = view.hand.iter().map(|d| d.id).collect();
    if all.len() > 1 {
        assert_eq!(
            scene_with(&view, &options, &[], &all).prompts,
            Vec::<Prompt>::new()
        );
    }
    Ok(())
}

#[test]
fn retry_is_picked_on_the_board() -> Result<(), String> {
    let mut view = placing("S00")?.view(CPT);
    view.retry = 1;
    let scene = scene_with(&view, &choices(vec![Step::SpendRetry]), &[], &[]);
    assert!(
        element(&scene.instruments, Anchor::RetryToken(0))?
            .click
            .is_some()
    );
    assert_eq!(scene.prompts, Vec::<Prompt>::new());
    Ok(())
}

#[test]
fn stuck_gear_shows_blockers() -> Result<(), String> {
    let view = engine("S12")?.view(CPT);
    let scene = scene_for(&view, &[]);
    let gear = view.panel.station(StationKind::Gear).count();
    assert_ne!(gear, 0);
    assert_eq!(count(&scene.panel, |e| e.art == ArtKey::Blocker), gear);
    assert_eq!(
        count(&scene.panel, |e| matches!(e.art, ArtKey::Slot(_))
            && matches!(e.at, Anchor::Slot(id) if id.station == StationKind::Gear)
            && e.look == Look::Disabled),
        gear
    );
    Ok(())
}

#[test]
fn retry_tokens_leave_the_steps_already_reached() -> Result<(), String> {
    let view = engine("S00")?.view(CPT);
    let scene = scene_for(&view, &[]);
    let remaining = view.descent.steps.iter().filter(|step| step.retry).count();
    assert!(view.descent.steps.iter().any(|s| s.retry));
    assert_eq!(count(&scene.descent, |e| e.art == ArtKey::Retry), remaining);
    assert!(
        scene
            .descent
            .elements
            .iter()
            .any(|e| e.at == Anchor::StepRetry(view.descent.current))
    );
    let view = placing("S00")?.view(CPT);
    let scene = scene_for(&view, &[]);
    assert!(
        !scene
            .descent
            .elements
            .iter()
            .any(|e| e.at == Anchor::StepRetry(view.descent.current))
    );
    Ok(())
}

#[test]
fn the_horizon_turns_with_the_tilt() -> Result<(), String> {
    let mut view = engine("S00")?.view(CPT);
    let level = scene_for(&view, &[]);
    assert!(element(&level.instruments, Anchor::TiltNeedle)?.turn.abs() < f32::EPSILON);
    view.tilt = view.tuning.max_tilt;
    let banked = scene_for(&view, &[]);
    let needle = element(&banked.instruments, Anchor::TiltNeedle)?;
    assert!((needle.turn - 45.0).abs() < f32::EPSILON);
    assert_eq!(needle.look, Look::Idle);
    view.tilt = -view.tuning.max_tilt - 1;
    let stalled = scene_for(&view, &[]);
    let needle = element(&stalled.instruments, Anchor::TiltNeedle)?;
    assert!(needle.turn < -45.0);
    assert_eq!(needle.look, Look::Disabled);
    Ok(())
}

#[test]
fn the_speed_scale_follows_the_drag_thresholds() -> Result<(), String> {
    let mut view = engine("S00")?.view(CPT);
    view.final_speed = Some(9);
    let scene = scene_for(&view, &[]);
    let zone_count = |z: Zone| count(&scene.instruments, |e| e.art == ArtKey::SpeedCell(z));
    assert_eq!(zone_count(Zone::Slow), usize::from(view.low - 2));
    assert_eq!(
        zone_count(Zone::Steady),
        usize::from(view.high - view.low + 1)
    );
    assert_eq!(zone_count(Zone::Fast), usize::from(12 - view.high));
    assert_eq!(
        element(&scene.instruments, Anchor::SpeedCell(9))?.look,
        Look::Selected
    );
    Ok(())
}

#[test]
fn tokens_and_reserves_show() -> Result<(), String> {
    let mut view = engine("S00")?.view(CPT);
    view.focus_tokens = 2;
    view.retry = 1;
    view.reserve = 2;
    view.partner_reserve = 1;
    let scene = scene_for(&view, &[]);
    let held = |art: ArtKey| count(&scene.instruments, |e| e.art == art && e.look == Look::Idle);
    assert_eq!(held(ArtKey::Focus), 2);
    assert_eq!(held(ArtKey::Retry), 1);
    let crew = element(&scene.instruments, Anchor::Note(Note::Crew))?;
    assert!(
        crew.label.contains("+1") && crew.label.contains("you +2"),
        "{}",
        crew.label
    );
    Ok(())
}

#[test]
fn the_descent_shows_each_weather_badge() -> Result<(), String> {
    let view = engine("S13")?.view(CPT);
    let scene = scene_for(&view, &[]);
    let weather: usize = view.descent.steps.iter().map(|s| s.weather.len()).sum();
    assert_ne!(weather, 0);
    assert_eq!(
        count(&scene.descent, |e| matches!(e.art, ArtKey::Weather(_))),
        weather
    );
    Ok(())
}

#[test]
fn everything_on_a_board_has_a_hint() -> Result<(), String> {
    let view = placing("S13")?.view(CPT);
    let scene = scene_for(&view, &[]);
    for board in scene.boards() {
        for element in &board.elements {
            let plain = matches!(element.art, ArtKey::Plate(_) | ArtKey::Readout);
            assert!(plain || !element.hint.is_empty(), "{element:?}");
        }
    }
    Ok(())
}

/// The kind of a step, for counting which kinds the coverage walk met.
const fn kind(step: &Step) -> &'static str {
    match step {
        Step::Ready => "ready",
        Step::Die(_) => "die",
        Step::Slot(_) => "slot",
        Step::Focus(_) => "focus",
        Step::SpendRetry => "retry",
        Step::Reroll(_) => "reroll",
        Step::Token(_) => "token",
        Step::Ability(_) => "ability",
        Step::DeclineAbility => "decline ability",
    }
}

/// Every choice at `path` and below (up to `budget` levels visited) is on a board or a
/// planned prompt; a reroll is confirmed by marking its dice.
fn check_tree(
    view: &CockpitView,
    path: &mut Vec<Step>,
    budget: &mut usize,
    seen: &mut BTreeSet<&'static str>,
    skin: &Skin,
) -> Result<(), String> {
    if *budget == 0 {
        return Ok(());
    }
    *budget -= 1;
    let options = view.options(path);
    let scene = scene_with(view, &options, path, &[]);
    if let Some(prompt) = scene.prompts.iter().find(|p| p.fallback) {
        return Err(format!("{path:?}: only the list offers {}", prompt.label));
    }
    let main_scene = build(
        Input {
            view,
            choices: &options,
            steps: path,
            marked: &[],
        },
        &SkinLayout(skin),
    );
    let visible = main_scene.boards();
    for (index, choice) in options.iter().enumerate() {
        seen.insert(kind(choice.step()));
        if !matches!(choice.step(), Step::Reroll(_))
            && !visible
                .iter()
                .flat_map(|board| &board.elements)
                .any(|e| e.picks() == Some(index))
            && !main_scene
                .prompts
                .iter()
                .any(|prompt| prompt.click == Click::Pick(index) && !prompt.fallback)
        {
            return Err(format!(
                "{path:?}: combined panel has no visible choice for {}",
                choice.step()
            ));
        }
        if let Step::Reroll(dice) = choice.step() {
            let marked = scene_with(view, &options, path, dice);
            let confirms = marked
                .prompts
                .iter()
                .any(|p| p.click == Click::Pick(index) && !p.fallback);
            if !confirms {
                return Err(format!("{path:?}: no confirm for {}", choice.step()));
            }
        }
        if let Choice::More(step) = choice {
            path.push(step.clone());
            check_tree(view, path, budget, seen, skin)?;
            path.pop();
        }
    }
    Ok(())
}

#[test]
fn every_choice_has_a_place_on_the_boards_or_a_prompt() -> Result<(), String> {
    let catalogue = Catalogue::bundled().map_err(|e| e.to_string())?;
    let skin = Skin::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("assets"))?;
    let mut seen = BTreeSet::new();
    for info in catalogue.scenarios() {
        let scenario = catalogue.scenario(&info.id).map_err(|e| e.to_string())?;
        let (mut engine, _) = Engine::<GlidePath>::new(scenario, 7).map_err(|e| e.to_string())?;
        for turn in 0..60_usize {
            let Status::Awaiting(seats) = engine.status() else {
                break;
            };
            for seat in &seats {
                let view = engine.view(*seat);
                check_tree(&view, &mut Vec::new(), &mut 300, &mut seen, &skin)
                    .map_err(|e| format!("{} turn {turn}, {seat}: {e}", info.id))?;
            }
            let seat = *seats.get(turn % seats.len().max(1)).ok_or("no seat")?;
            let actions = all_actions(&engine.view(seat));
            let action = actions
                .get(turn % actions.len().max(1))
                .ok_or("no action")?
                .clone();
            engine
                .submit(seat, action, Duration::ZERO)
                .map_err(|e| e.to_string())?;
        }
    }
    for want in ["ready", "die", "slot", "focus", "token", "ability"] {
        assert!(seen.contains(want), "never met {want}: {seen:?}");
    }
    Ok(())
}

/// The first bundled scenario with `tag`.
fn scenario_with(tag: ModuleTag) -> Result<String, String> {
    let catalogue = Catalogue::bundled().map_err(|e| e.to_string())?;
    catalogue
        .scenarios()
        .into_iter()
        .find(|info| info.modules.contains(&tag))
        .map(|info| info.id)
        .ok_or_else(|| format!("no scenario has {tag:?}"))
}

#[test]
fn every_module_in_play_shows_on_the_modules_board() -> Result<(), String> {
    let catalogue = Catalogue::bundled().map_err(|e| e.to_string())?;
    let mut met = BTreeSet::new();
    for info in catalogue.scenarios() {
        let view = engine(&info.id)?.view(CPT);
        let scene = scene_for(&view, &[]);
        let board = &scene.modules;
        for element in &board.elements {
            assert!(board.rect(element).is_some(), "{}: {element:?}", info.id);
        }
        for tag in &info.modules {
            let shown = match tag {
                ModuleTag::Timer
                | ModuleTag::EngineOut
                | ModuleTag::StuckGear
                | ModuleTag::RadioSilence
                | ModuleTag::LateClearance => {
                    board.elements.iter().any(|e| e.art == ArtKey::Badge(*tag))
                }
                _ => element(board, Anchor::Module(*tag))?.art == ArtKey::Module(*tag),
            };
            assert!(shown, "{}: {tag:?} is not shown", info.id);
            met.insert(format!("{tag:?}"));
        }
        assert_eq!(
            count(board, |e| matches!(e.art, ArtKey::Ability(_))),
            view.abilities.in_play.len(),
            "{}",
            info.id
        );
    }
    // Every module appears in some bundled scenario.
    assert_eq!(met.len(), crate::ui::art::MODULES.len(), "{met:?}");
    Ok(())
}

#[test]
fn nothing_in_play_leaves_the_modules_board_empty() -> Result<(), String> {
    let view = engine("S00")?.view(CPT);
    let scene = scene_for(&view, &[]);
    assert_eq!(scene.modules.elements.len(), 1);
    assert!(scene.modules.layout.height.abs() < f32::EPSILON);
    Ok(())
}

#[test]
fn the_fuel_gauge_and_wind_dial_follow_the_state() -> Result<(), String> {
    let mut view = engine(&scenario_with(ModuleTag::Fuel)?)?.view(CPT);
    if let Some(fuel) = &mut view.modules.fuel {
        fuel.level = 5;
    }
    let scene = scene_for(&view, &[]);
    let full = count(&scene.modules, |e| {
        e.art == ArtKey::FuelCell && e.look == Look::Idle
    });
    assert_eq!(full, 5);

    let mut view = engine(&scenario_with(ModuleTag::Wind)?)?.view(CPT);
    let wind = view.modules.wind.as_mut().ok_or("no wind")?;
    wind.position = 2;
    let scene = scene_for(&view, &[]);
    assert_eq!(
        element(&scene.modules, Anchor::ModuleCell(ModuleTag::Wind, 2))?.look,
        Look::Selected
    );
    Ok(())
}

#[test]
fn faults_show_face_down_until_revealed() -> Result<(), String> {
    let mut view = engine(&scenario_with(ModuleTag::SystemFaults)?)?.view(CPT);
    let faults = view.modules.faults.as_mut().ok_or("no faults")?;
    let first = faults.hidden.first().copied().ok_or("no hidden fault")?;
    faults.hidden.retain(|f| *f != first);
    faults.active.push(first);
    let hidden = faults.hidden.len();
    let scene = scene_for(&view, &[]);
    let token = element(
        &scene.modules,
        Anchor::ModuleCell(ModuleTag::SystemFaults, 0),
    )?;
    assert_eq!(token.art, ArtKey::Fault(Some(first)));
    assert!(token.label.starts_with(first.name()), "{}", token.label);
    assert_eq!(
        count(&scene.modules, |e| e.art == ArtKey::Fault(None)),
        hidden
    );
    Ok(())
}

#[test]
fn illustrated_modules_follow_state_and_remain_interactive() -> Result<(), String> {
    let normal = placing("S05")?.view(CPT);
    let scene = main_scene(&normal, &[])?;
    let wind = scene.module_board(Board::Wind).ok_or("no wind board")?;
    assert_eq!(element(wind, Anchor::Board)?.turn, 0.0);
    let mut view = placing("S14")?.view(CPT);
    let wind = view.modules.wind.as_mut().ok_or("no wind")?;
    wind.position = 2;
    let trainee = view.modules.trainee.as_mut().ok_or("no trainee")?;
    trainee.row.remove(0);
    trainee.taken_left = 1;
    let scene = main_scene(&view, &[])?;
    let trainee = scene
        .module_board(Board::Trainee)
        .ok_or("no trainee board")?;
    assert!(element(trainee, Anchor::ModuleCell(ModuleTag::Trainee, 0)).is_err());
    assert!(matches!(
        element(trainee, Anchor::ModuleCell(ModuleTag::Trainee, 1))?.art,
        ArtKey::TraineeToken(_)
    ));
    let wind = scene.module_board(Board::Wind).ok_or("no wind board")?;
    assert_eq!(element(wind, Anchor::Board)?.turn, 180.0);
    assert_eq!(element(wind, Anchor::WindPlane)?.turn, 36.0);
    let icy = scene.module_board(Board::Icy).ok_or("no icy board")?;
    assert_eq!(
        count(icy, |element| matches!(element.art, ArtKey::MainLight(_))),
        0
    );
    for board in scene.boards() {
        for element in &board.elements {
            assert!(
                board.rect(element).is_some(),
                "{:?}: {element:?}",
                board.layout.board
            );
        }
    }

    let mut fuel_view = engine(&scenario_with(ModuleTag::FuelLeak)?)?.view(CPT);
    let fuel = fuel_view.modules.fuel.as_mut().ok_or("no fuel")?;
    fuel.level = 0;
    let scene = main_scene(&fuel_view, &[])?;
    let board = scene.module_board(Board::Fuel).ok_or("no fuel board")?;
    assert_eq!(element(board, Anchor::FuelMarker)?.label, "0");
    assert!(
        board
            .elements
            .iter()
            .any(|e| e.art == ArtKey::FuelLeakMarker)
    );
    Ok(())
}

#[test]
fn illustrated_faults_block_choices_until_cleared() -> Result<(), String> {
    let mut view = placing(&scenario_with(ModuleTag::SystemFaults)?)?.view(CPT);
    let fault = glide_path_rules::FaultId::F3;
    let faults = view.modules.faults.as_mut().ok_or("no faults")?;
    faults.hidden.retain(|f| *f != fault);
    faults.active.push(fault);
    let slot = SlotId::new(StationKind::Gear, 0);
    let die = view.hand.first_mut().ok_or("no die")?;
    die.value = 1;
    let steps = [Step::Die(*die)];
    let scene = main_scene(&view, &steps)?;
    let main = scene.main.as_ref().ok_or("no main board")?;
    assert!(
        main.elements
            .iter()
            .any(|e| e.at == Anchor::Slot(slot) && e.art == ArtKey::Blocker)
    );
    assert!(
        main.elements
            .iter()
            .all(|e| e.at != Anchor::Slot(slot) || e.click.is_none())
    );
    let board = scene.module_board(Board::Faults).ok_or("no fault board")?;
    assert_eq!(
        element(board, Anchor::ModuleCell(ModuleTag::SystemFaults, 0))?.art,
        ArtKey::Fault(Some(fault))
    );
    view.modules
        .faults
        .as_mut()
        .ok_or("no faults")?
        .active
        .clear();
    let cleared = main_scene(&view, &steps)?;
    assert!(
        !cleared
            .main
            .as_ref()
            .ok_or("no main board")?
            .elements
            .iter()
            .any(|e| e.at == Anchor::Slot(slot) && e.art == ArtKey::Blocker)
    );
    assert!(
        cleared
            .main
            .as_ref()
            .ok_or("no main board")?
            .elements
            .iter()
            .any(|e| e.at == Anchor::Slot(slot) && e.click.is_some())
    );
    assert!(
        !cleared
            .module_board(Board::Faults)
            .ok_or("no fault board")?
            .elements
            .iter()
            .any(|e| e.art == ArtKey::Fault(Some(fault)))
    );
    Ok(())
}

#[test]
fn custom_module_tracks_use_the_fallback() -> Result<(), String> {
    let mut view = placing("S14")?.view(CPT);
    view.tuning.wind_values = vec![0, 0, 0];
    view.modules.wind.as_mut().ok_or("no wind")?.values = vec![0, 0, 0];
    view.modules.icy.as_mut().ok_or("no icy brakes")?.rungs = vec![2, 4, 6];
    let scene = main_scene(&view, &[])?;
    assert!(scene.module_board(Board::Wind).is_none());
    assert!(scene.module_board(Board::Icy).is_none());
    assert!(
        scene
            .modules
            .elements
            .iter()
            .any(|e| e.art == ArtKey::Module(ModuleTag::Wind))
    );
    assert!(
        scene
            .panel
            .elements
            .iter()
            .any(|e| matches!(e.at, Anchor::Slot(id) if id.station == StationKind::IcyRung))
    );
    let mut fuel_view = engine(&scenario_with(ModuleTag::Fuel)?)?.view(CPT);
    fuel_view.tuning.fuel = 30;
    fuel_view.modules.fuel.as_mut().ok_or("no fuel")?.level = 30;
    let scene = main_scene(&fuel_view, &[])?;
    assert!(scene.module_board(Board::Fuel).is_none());
    assert!(
        scene
            .modules
            .elements
            .iter()
            .any(|e| e.art == ArtKey::Module(ModuleTag::Fuel))
    );
    Ok(())
}

#[test]
fn ability_cards_show_their_state_and_can_be_used() -> Result<(), String> {
    let mut view = placing("S00")?.view(CPT);
    view.abilities.in_play = vec![AbilityId::Adaptation, AbilityId::Mastery];
    let options = choices([Step::Ability(AbilityId::Adaptation)]);
    let scene = scene_with(&view, &options, &[], &[]);
    let card = element(&scene.modules, Anchor::Card(0))?;
    assert_eq!(card.art, ArtKey::Ability(AbilityId::Adaptation));
    assert_eq!(card.click, Some(Click::Pick(0)));
    let passive = element(&scene.modules, Anchor::Card(1))?;
    assert!(passive.label.contains("always on"), "{}", passive.label);
    assert_eq!(passive.click, None);
    view.abilities.adapted.push(CPT);
    let scene = scene_for(&view, &[]);
    assert_eq!(
        element(&scene.modules, Anchor::Card(0))?.look,
        Look::Disabled
    );
    Ok(())
}

#[test]
fn ability_windows_make_slots_and_dice_clickable() -> Result<(), String> {
    use glide_path_rules::{Phase, Resume, Window};
    let mut view = placing("S00")?.view(FO);
    view.phase = Phase::Window {
        window: Window::Synchronisation { by: CPT, value: 3 },
        waiting: vec![FO],
    };
    let target = SlotId::new(StationKind::Attitude, 0);
    let scene = main_scene(&view, &[])?;
    assert!(
        element(
            scene.main.as_ref().ok_or("no main board")?,
            Anchor::Slot(target)
        )?
        .click
        .is_some()
    );

    view.phase = Phase::Window {
        window: Window::WorkingTogether {
            by: CPT,
            die: DieId(0),
            value: 3,
            resume: Resume::Placement {
                active: CPT,
                retried: false,
            },
        },
        waiting: vec![FO],
    };
    view.abilities.in_play = vec![AbilityId::WorkingTogether];
    let scene = scene_for(&view, &[]);
    assert!(element(&scene.hand, Anchor::HandDie(0))?.click.is_some());
    let offered = element(&scene.modules, Anchor::CardDie(0))?;
    assert_eq!(offered.art, ArtKey::Die(CPT, 3));
    assert_eq!(offered.label, "3");
    Ok(())
}
