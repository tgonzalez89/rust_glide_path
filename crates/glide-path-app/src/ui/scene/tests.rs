use std::collections::BTreeSet;
use std::time::Duration;

use glide_path_rules::{
    AbilityId, Action, Catalogue, CockpitView, DieId, GlidePath, ModuleTag, Seat, StationKind, Step,
};
use tabletop_core::choice::{ActionTree, Choice, all_actions};
use tabletop_core::{Engine, Status};

use super::{BoardScene, Click, Element, Input, Look, Prompt, Scene, build};
use crate::ui::art::{Anchor, ArtKey, Note, Zone};
use crate::ui::layout::CodeLayout;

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
fn the_route_shows_the_plane_runway_and_traffic() -> Result<(), String> {
    let view = engine("S00")?.view(CPT);
    let scene = scene_for(&view, &[]);
    let route = &scene.route;
    let plane = route
        .elements
        .iter()
        .find(|e| e.art == ArtKey::Plane)
        .ok_or("no plane")?;
    assert_eq!(plane.at, Anchor::PlaneSpot(view.route.current));
    assert_eq!(count(route, |e| e.art == ArtKey::Runway), 1);
    let traffic: usize = view.route.segments.iter().filter(|s| s.traffic > 0).count();
    assert_eq!(count(route, |e| e.art == ArtKey::Traffic), traffic);
    Ok(())
}

#[test]
fn the_briefing_offers_ready_and_marks_the_current_step() -> Result<(), String> {
    let view = engine("S00")?.view(CPT);
    let scene = scene_for(&view, &[]);
    assert_eq!(count(&scene.hand, |e| e.click.is_some()), 0);
    assert_eq!(scene.prompts.len(), 1);
    assert_eq!(
        scene.prompts.first().map(|p| p.label.as_str()),
        Some("Ready")
    );
    assert!(scene.guide.contains("Ready"), "{}", scene.guide);
    let current = scene
        .descent
        .elements
        .iter()
        .find(|e| e.look == Look::Selected)
        .ok_or("no current step")?;
    assert_eq!(current.at, Anchor::Step(view.descent.current));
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
fn tower_liaison_picks_a_segment() -> Result<(), String> {
    let view = placing("S00")?.view(CPT);
    let options = choices([Step::Ahead(1), Step::Ahead(2)]);
    let scene = scene_with(&view, &options, &[], &[]);
    let current = view.route.current;
    assert_eq!(
        element(&scene.route, Anchor::Segment(current + 1))?.click,
        Some(Click::Pick(0))
    );
    assert_eq!(
        element(&scene.route, Anchor::Segment(current + 2))?.click,
        Some(Click::Pick(1))
    );
    assert_eq!(element(&scene.route, Anchor::Segment(current))?.click, None);
    assert_eq!(scene.prompts, Vec::<Prompt>::new());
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
fn set_aside_and_retry_are_picked_on_the_boards() -> Result<(), String> {
    let mut view = placing("S00")?.view(CPT);
    view.retry = 1;
    // The rules offer one die per value.
    let mut steps: Vec<Step> = Vec::new();
    for die in &view.hand {
        if !steps
            .iter()
            .any(|s| matches!(s, Step::SetAside(d) if d.value == die.value))
        {
            steps.push(Step::SetAside(*die));
        }
    }
    steps.push(Step::SpendRetry);
    let scene = scene_with(&view, &choices(steps), &[], &[]);
    assert_eq!(count(&scene.hand, |e| e.click.is_some()), view.hand.len());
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
    let ahead = view
        .descent
        .steps
        .iter()
        .enumerate()
        .filter(|(index, step)| step.retry && *index > view.descent.current)
        .count();
    assert!(view.descent.steps.iter().any(|s| s.retry));
    assert_eq!(count(&scene.descent, |e| e.art == ArtKey::Retry), ahead);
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
        Step::Ahead(_) => "ahead",
        Step::SpendRetry => "retry",
        Step::Reroll(_) => "reroll",
        Step::Token(_) => "token",
        Step::SetAside(_) => "set aside",
        Step::Ability(_) => "ability",
        Step::Pass => "pass",
    }
}

/// Every choice at `path` and below (up to `budget` levels visited) is on a board or a
/// planned prompt; a reroll is confirmed by marking its dice.
fn check_tree(
    view: &CockpitView,
    path: &mut Vec<Step>,
    budget: &mut usize,
    seen: &mut BTreeSet<&'static str>,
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
    for (index, choice) in options.iter().enumerate() {
        seen.insert(kind(choice.step()));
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
            check_tree(view, path, budget, seen)?;
            path.pop();
        }
    }
    Ok(())
}

#[test]
fn every_choice_has_a_place_on_the_boards_or_a_prompt() -> Result<(), String> {
    let catalogue = Catalogue::bundled().map_err(|e| e.to_string())?;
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
                check_tree(&view, &mut Vec::new(), &mut 300, &mut seen)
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
    assert_eq!(met.len(), 11, "{met:?}");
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

    let mut view = engine(&scenario_with(ModuleTag::Crosswind)?)?.view(CPT);
    let wind = view.modules.wind.as_mut().ok_or("no wind")?;
    wind.position = 2;
    let scene = scene_for(&view, &[]);
    assert_eq!(
        element(&scene.modules, Anchor::ModuleCell(ModuleTag::Crosswind, 2))?.look,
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
fn ability_cards_show_their_state_and_can_be_used() -> Result<(), String> {
    let mut view = placing("S00")?.view(CPT);
    view.abilities.in_play = vec![AbilityId::SecondLook, AbilityId::TowerLiaison];
    let options = choices([Step::Ability(AbilityId::SecondLook)]);
    let scene = scene_with(&view, &options, &[], &[]);
    let card = element(&scene.modules, Anchor::Card(0))?;
    assert_eq!(card.art, ArtKey::Ability(AbilityId::SecondLook));
    assert_eq!(card.click, Some(Click::Pick(0)));
    let passive = element(&scene.modules, Anchor::Card(1))?;
    assert!(passive.label.contains("always on"), "{}", passive.label);
    assert_eq!(passive.click, None);
    view.abilities.used.push(AbilityId::SecondLook);
    view.abilities.second_look.push(CPT);
    let scene = scene_for(&view, &[]);
    assert_eq!(
        element(&scene.modules, Anchor::Card(0))?.look,
        Look::Disabled
    );
    Ok(())
}
