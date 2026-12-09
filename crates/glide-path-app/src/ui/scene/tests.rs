use std::collections::BTreeSet;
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
    BoardLayout, CodeLayout, Layout, TRACK_DESCENT_X, TRACK_ROUTE_X, track_left,
};
use crate::ui::skin::{Skin, SkinLayout, fixture_skin};

const CPT: Seat = Seat::Captain;
const FO: Seat = Seat::FirstOfficer;

#[test]
fn board_and_cockpit_bounds_include_negative_and_rotated_overflow() -> Result<(), String> {
    use crate::ui::layout::Rect;
    let mut scene = main_scene(&placing("S00")?.view(CPT), &[])?;
    let main = scene.main.as_mut().ok_or("missing main")?;
    let mut anchors = main.layout.anchors().to_vec();
    let axis = anchors
        .iter_mut()
        .find(|(a, _)| *a == Anchor::Axis)
        .ok_or("missing axis")?;
    axis.1 = Rect::new(-60.0, -40.0, 100.0, 200.0);
    main.layout = BoardLayout::plate(Board::Main, main.layout.width, main.layout.height, &anchors);
    main.elements.push({
        let mut axis = Element::new(ArtKey::Axis, "Axis", Anchor::Axis);
        axis.turn = 90.0;
        axis
    });
    let bounds = main.bounds();
    assert!(bounds.x <= -110.0);
    assert!(bounds.y <= -40.0);
    let expected_x = main
        .layout
        .get(Anchor::ApproachWindow)
        .ok_or("missing approach origin")?
        .x;
    let frame = scene.frame_bounds();
    assert!(frame.x <= -110.0);
    assert!(frame.w >= scene.main.as_ref().ok_or("main")?.layout.width + 110.0);
    assert_eq!(
        scene
            .main
            .as_ref()
            .ok_or("main")?
            .layout
            .get(Anchor::ApproachWindow)
            .ok_or("window")?
            .x,
        expected_x
    );
    Ok(())
}

fn engine(id: &str) -> Result<Engine<GlidePath>, String> {
    let catalogue = Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
        .map_err(|e| e.to_string())?;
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
    let skin = fixture_skin()?;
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

#[test]
fn reference_geometry_preserves_original_board_positions() -> Result<(), String> {
    let skin = fixture_skin()?;
    let layout = SkinLayout(&skin);
    for id in [
        "S00",
        "S05",
        "S14",
        &scenario_with(ModuleTag::Fuel)?,
        &scenario_with(ModuleTag::SystemFaults)?,
    ] {
        let view = placing(id)?.view(CPT);
        let mut pairs = vec![(
            CodeLayout::main_board(&view),
            layout.main(&view).ok_or("main")?,
        )];
        for kind in [
            Board::Fuel,
            Board::Trainee,
            Board::Icy,
            Board::Faults,
            Board::Wind,
        ] {
            if let Some(old) = CodeLayout::module_board(kind, &view) {
                pairs.push((old, layout.module_board(kind, &view).ok_or("module")?));
            }
        }
        for (old, new) in pairs {
            for (anchor, expected) in old.anchors() {
                if matches!(
                    anchor,
                    Anchor::FocusToken(_) | Anchor::RetryToken(_) | Anchor::SlotLight(_)
                ) {
                    continue;
                }
                let actual = new.get(*anchor).ok_or_else(|| format!("{id} {anchor:?}"))?;
                let area = matches!(anchor, Anchor::Board);
                let origin = matches!(anchor, Anchor::IcyOrigin | Anchor::ModuleOrigin(_));
                let pairs = if area {
                    vec![
                        (actual.x, expected.x * 1.25),
                        (actual.y, expected.y * 1.25),
                        (actual.w, expected.w * 1.25),
                        (actual.h, expected.h * 1.25),
                    ]
                } else if origin {
                    vec![(actual.x, expected.x * 1.25), (actual.y, expected.y * 1.25)]
                } else {
                    vec![
                        (
                            actual.x + actual.w / 2.0,
                            (expected.x + expected.w / 2.0) * 1.25,
                        ),
                        (
                            actual.y + actual.h / 2.0,
                            (expected.y + expected.h / 2.0) * 1.25,
                        ),
                    ]
                };
                for (a, b) in pairs {
                    assert!(
                        (a - b).abs() < 0.001,
                        "{id} {anchor:?}: {actual:?} != {expected:?}"
                    );
                }
            }
        }
    }
    Ok(())
}

#[test]
fn custom_geometry_controls_live_pieces_and_board_scaling() -> Result<(), String> {
    let text = include_str!("../../../tests/fixtures/board-geometry.ron")
        .replace(
            "board: Main, width: 607, height: 850",
            "board: Main, width: 800, height: 950",
        )
        .replace(
            "(Slot((station: Attitude, index: 0)), Point((142, 156)))",
            "(Slot((station: Attitude, index: 0)), Point((255, 175)))",
        );
    let mut skin = Skin::parse(&text)?;
    let fixture = fixture_skin()?;
    skin.art = fixture.art;
    let view = placing(&scenario_with(ModuleTag::Fuel)?)?.view(CPT);
    let layout = SkinLayout(&skin);
    let main = layout.main(&view).ok_or("main")?;
    let slot = SlotId::new(StationKind::Attitude, 0);
    assert_eq!(main.width, 800.0);
    assert_eq!(main.height, 950.0);
    assert_eq!(
        main.get(Anchor::Slot(slot)),
        Some(crate::ui::layout::Rect::new(254.5, 174.5, 1.0, 1.0))
    );
    assert_eq!(
        layout.module_board(Board::Fuel, &view).ok_or("fuel")?.width,
        118.0
    );
    let die = *view.hand.first().ok_or("no die")?;
    let steps = [Step::Die(die)];
    let options = view.options(&steps);
    let choice = options
        .iter()
        .position(|choice| *choice.step() == Step::Slot(slot))
        .ok_or("no attitude choice")?;
    let scene = build(
        Input {
            view: &view,
            choices: &options,
            steps: &steps,
            marked: &[],
        },
        &layout,
    );
    assert_eq!(
        scene
            .main
            .as_ref()
            .and_then(|b| b.layout.get(Anchor::Slot(slot))),
        main.get(Anchor::Slot(slot))
    );
    assert_eq!(
        element(scene.main.as_ref().ok_or("main scene")?, Anchor::Slot(slot))?.click,
        Some(Click::Pick(choice))
    );
    let mut changed = view.clone();
    changed.low = 12;
    changed.focus_tokens = 3;
    assert_ne!(
        layout.main(&changed).and_then(|b| b.get(Anchor::LowMarker)),
        main.get(Anchor::LowMarker)
    );
    assert!(
        layout
            .main(&changed)
            .and_then(|b| b.get(Anchor::FocusToken(2)))
            .is_some()
    );
    assert!(
        layout
            .main(&changed)
            .and_then(|b| b.get(Anchor::FocusToken(3)))
            .is_none()
    );
    Ok(())
}

#[test]
fn configured_marker_angles_and_supply_positions_follow_live_state() -> Result<(), String> {
    let text = include_str!("../../../tests/fixtures/board-geometry.ron")
        .replacen(
            "supplies: [",
            "track_rotations: [(LowDrag, [0, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100])], supplies: [",
            1,
        )
        .replacen(
            "(Focus, [(42.2, 742.2), (78.2, 742.2), (114.2, 742.2)])",
            "(Focus, [(55, 745), (95, 795), (135, 795)])",
            1,
        );
    let mut skin = Skin::parse(&text)?;
    skin.art = fixture_skin()?.art;
    let mut view = placing("S00")?.view(CPT);
    view.low = 3;
    view.focus_tokens = 2;
    let scene = build(
        Input {
            view: &view,
            choices: &[],
            steps: &[],
            marked: &[],
        },
        &SkinLayout(&skin),
    );
    let main = scene.main.as_ref().ok_or("main")?;
    assert_eq!(element(main, Anchor::LowMarker)?.turn, 10.0);
    assert_eq!(
        main.layout.get(Anchor::FocusToken(1)),
        Some(crate::ui::layout::Rect::new(94.5, 794.5, 1.0, 1.0))
    );
    assert!(
        Skin::parse(&text.replace("[0, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100]", "[0]")).is_err()
    );
    Ok(())
}

#[test]
fn authored_die_and_supply_angles_reach_scene_geometry() -> Result<(), String> {
    let text = include_str!("../../../tests/fixtures/board-geometry.ron")
        .replacen(
            "supplies: [",
            "rotations: [(Anchor(Slot((station: Attitude, index: 0))), 35), (Supply(Focus, 0), 70)], supplies: [",
            1,
        )
        .replacen(
            "size: 36, columns: 6, fill: 0.9",
            "size: 36, columns: 6, fill: 0.9, positions: [(55, 745)]",
            1,
        );
    let mut skin = Skin::parse(&text)?;
    skin.art = fixture_skin()?.art;
    let mut view = placing("S00")?.view(CPT);
    view.focus_tokens = 1;
    let scene = build(
        Input {
            view: &view,
            choices: &[],
            steps: &[],
            marked: &[],
        },
        &SkinLayout(&skin),
    );
    let main = scene.main.as_ref().ok_or("main")?;
    let slot = Anchor::Slot(SlotId::new(StationKind::Attitude, 0));
    assert_eq!(element(main, slot)?.turn, 35.0);
    assert_eq!(element(main, Anchor::FocusToken(0))?.turn, 70.0);
    Ok(())
}

#[test]
fn authored_fault_and_fault_slot_angles_follow_active_faults() -> Result<(), String> {
    let text = include_str!("../../../tests/fixtures/board-geometry.ron").replace(
        "fault_slots: [",
        "rotations: [(FaultSlot(0), 55), (Anchor(ModuleCell(SystemFaults, 0)), 30)], fault_slots: [",
    );
    let mut skin = Skin::parse(&text)?;
    skin.art = fixture_skin()?.art;
    let mut view = placing(&scenario_with(ModuleTag::SystemFaults)?)?.view(CPT);
    let fault = glide_path_rules::FaultId::F3;
    let faults = view.modules.faults.as_mut().ok_or("faults")?;
    faults.hidden.retain(|entry| *entry != fault);
    faults.active.push(fault);
    let scene = build(
        Input {
            view: &view,
            choices: &[],
            steps: &[],
            marked: &[],
        },
        &SkinLayout(&skin),
    );
    let board = scene.module_board(Board::Faults).ok_or("fault board")?;
    assert_eq!(
        element(board, Anchor::ModuleCell(ModuleTag::SystemFaults, 0))?.turn,
        30.0
    );
    assert_eq!(board.layout.turn(Anchor::Slot(fault.slot())), 55.0);
    Ok(())
}

#[test]
fn unexpected_main_slot_keeps_the_generated_panel() -> Result<(), String> {
    let mut view = placing("S00")?.view(CPT);
    let mut extra = view.panel.slots.first().cloned().ok_or("no slot")?;
    extra.id.index = 9;
    let id = extra.id;
    view.panel.slots.push(extra);
    let scene = main_scene(&view, &[])?;
    assert!(scene.main.is_none());
    assert!(element(&scene.panel, Anchor::Slot(id)).is_ok());
    Ok(())
}

#[test]
fn oversized_icy_board_keeps_its_controls_and_expands_the_cockpit() -> Result<(), String> {
    let text = include_str!("../../../tests/fixtures/board-geometry.ron");
    let mut skin = Skin::parse(text)?;
    skin.component_sizes.push((
        crate::ui::skin::ComponentKind::Board(Board::Icy),
        (804.0, 466.0),
    ));
    skin.art = fixture_skin()?.art;
    let view = placing(&scenario_with(ModuleTag::IcyRunway)?)?.view(CPT);
    let options = view.options(&[]);
    let scene = build(
        Input {
            view: &view,
            choices: &options,
            steps: &[],
            marked: &[],
        },
        &SkinLayout(&skin),
    );
    let icy = scene.module_board(Board::Icy).ok_or("missing icy board")?;
    assert_eq!(icy.layout.width, 804.0);
    assert!(
        icy.elements
            .iter()
            .any(|e| matches!(e.at, Anchor::Slot(id) if id.station == StationKind::IcyRung))
    );
    let origin = scene
        .module_origin(Board::Icy)
        .ok_or("missing icy origin")?;
    assert!(scene.frame_bounds().w >= origin.x + icy.layout.width);
    Ok(())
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
fn missing_assets_use_the_code_drawn_scene() -> Result<(), String> {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "glide-path-no-assets-{}-{unique}",
        std::process::id()
    ));
    assert!(!root.exists());
    let skin = Skin::load(&root)?;
    for id in ["S00", "S14", "YUL"] {
        let engine = placing(id)?;
        for seat in [CPT, FO] {
            let view = engine.view(seat);
            let options = view.options(&[]);
            let scene = build(
                Input {
                    view: &view,
                    choices: &options,
                    steps: &[],
                    marked: &[],
                },
                &SkinLayout(&skin),
            );
            assert_eq!(scene, scene_for(&view, &[]), "{id} {seat:?}");
        }
    }
    Ok(())
}

#[test]
fn the_route_shows_individual_traffic() -> Result<(), String> {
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
fn penguin_routes_use_penguin_pieces_on_both_tracks() -> Result<(), String> {
    let mut view = engine("S00")?.view(CPT);
    view.route.traffic_marker = glide_path_rules::TrafficMarker::Penguin;
    view.route.segments.first_mut().ok_or("segment")?.traffic = 2;
    for scene in [scene_for(&view, &[]), main_scene(&view, &[])?] {
        for board in [&scene.route, &scene.route_overview] {
            assert_eq!(
                element(board, Anchor::SegmentTrafficPiece(0, 0))?.art,
                ArtKey::Penguin
            );
            assert_eq!(
                element(board, Anchor::SegmentTrafficPiece(0, 1))?.art,
                ArtKey::Penguin
            );
            assert_eq!(count(board, |e| e.art == ArtKey::Traffic), 0);
        }
    }
    Ok(())
}

#[test]
fn illustrated_track_and_header_slide_together_with_live_traffic() -> Result<(), String> {
    let mut view = engine("KBP-1")?.view(CPT);
    let before = main_scene(&view, &[])?;
    assert_eq!(
        element(&before.route, Anchor::ScenarioArtwork)?.art,
        SkinLayout(&fixture_skin()?)
            .scenario_art("KBP-1")
            .ok_or("header")?
    );
    assert_eq!(
        element(&before.route, Anchor::ApproachArtwork)?.art,
        SkinLayout(&fixture_skin()?)
            .approach_art(&view.route.id)
            .ok_or("track")?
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
        assert!((after_y - before_y - 96.0).abs() < 0.01);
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
    let source_height = 96.0 * f32::from(rows) + 10.0;
    for (index, _) in view.route.segments.iter().enumerate() {
        let row = view.route.segments.len() - 1 - index;
        let tile = before
            .route
            .layout
            .get(Anchor::Segment(index))
            .ok_or("tile")?;
        let row = u16::try_from(row).map_err(|e| e.to_string())?;
        let image_row = track.y + 96.0 * f32::from(row) * track.h / source_height;
        assert!((image_row - tile.y).abs() < 0.01);
    }
    Ok(())
}

#[test]
fn custom_openings_align_both_track_kinds_through_every_position() -> Result<(), String> {
    use crate::ui::asset_paths::IdKind;
    let text = include_str!("../../../tests/fixtures/board-geometry.ron")
        .replace(
            "(ApproachWindow, Point((190, 50)))",
            "(ApproachWindow, Point((110, 75)))",
        )
        .replace(
            "(DescentWindow, Point((419, 50)))",
            "(DescentWindow, Point((420, 70)))",
        )
        .replace("bottom: 10, height: 96", "bottom: 10, height: 120");
    let fixture = fixture_skin()?;
    let mut skin = Skin::parse(&text)?;
    skin.art = fixture
        .art
        .iter()
        .filter(|a| !matches!(a.key, ArtKey::ApproachTrack(_) | ArtKey::ScenarioArtwork(_)))
        .cloned()
        .collect();
    let view = engine("YUL")?.view(CPT);
    skin.add_id(IdKind::Approach, view.route.id.clone(), "route.png".into());
    skin.add_id(
        IdKind::Scenario,
        view.scenario_id.clone(),
        "header.png".into(),
    );
    skin.add_id(
        IdKind::Altitude,
        view.descent.id.clone(),
        "altitude.png".into(),
    );
    for main in [false, true] {
        for illustrated in [false, true] {
            let mut variant = skin.clone();
            if !main {
                variant
                    .art
                    .retain(|art| art.key != ArtKey::Plate(Board::Main));
            }
            if !illustrated {
                variant.art.retain(|art| {
                    !matches!(art.key, ArtKey::ApproachTrack(_) | ArtKey::AltitudeTrack(_))
                });
            }
            check_track_alignment(view.clone(), &variant, main, illustrated)?;
        }
    }
    Ok(())
}

fn check_track_alignment(
    mut view: CockpitView,
    skin: &Skin,
    main: bool,
    illustrated: bool,
) -> Result<(), String> {
    let layout = SkinLayout(skin);
    let mut previous: Option<f32> = None;
    for index in 0..view.descent.steps.len() {
        view.route.current = index;
        view.descent.current = index;
        let scene = build(
            Input {
                view: &view,
                choices: &[],
                steps: &[],
                marked: &[],
            },
            &layout,
        );
        assert_eq!(scene.main.is_some(), main);
        assert_eq!(
            scene
                .route
                .elements
                .iter()
                .any(|e| matches!(e.art, ArtKey::ApproachTrack(_))),
            illustrated
        );
        assert_eq!(
            scene
                .descent
                .elements
                .iter()
                .any(|e| matches!(e.art, ArtKey::AltitudeTrack(_))),
            illustrated
        );
        for (board, cells, anchor) in [
            (Board::Route, &scene.route.layout, Anchor::Segment(index)),
            (Board::Descent, &scene.descent.layout, Anchor::Step(index)),
        ] {
            let window = scene.track_window(board).ok_or("window")?;
            let cell = cells.get(anchor).ok_or("cell")?;
            let (left, top) = scene.track_position(board).ok_or("position")?;
            assert!((left + cell.x + cell.w / 2.0 - window.x - window.w / 2.0).abs() < 0.01);
            assert!(
                (top + cell.y + cell.h / 2.0 - scene.preview_height() - window.y - window.h / 2.0)
                    .abs()
                    < 0.01
            );
        }
        let header = scene
            .route
            .layout
            .get(Anchor::ScenarioArtwork)
            .ok_or("header")?;
        let track = scene
            .route
            .layout
            .get(Anchor::ApproachArtwork)
            .ok_or("track")?;
        assert!((header.y + header.h - track.y).abs() < 0.01);
        if let Some(old) = previous {
            let dy = scene.track_top(Board::Route).ok_or("top")? - old;
            let pitch = scene.route.layout.get(Anchor::Segment(0)).ok_or("first")?.y
                - scene
                    .route
                    .layout
                    .get(Anchor::Segment(1))
                    .ok_or("second")?
                    .y;
            assert!((dy - pitch).abs() < 0.01);
        }
        previous = scene.track_top(Board::Route);
    }
    Ok(())
}

#[test]
fn illustrated_altitude_tracks_follow_live_retry_without_inspecting_printing() -> Result<(), String>
{
    use crate::ui::asset_paths::IdKind;
    let mut view = engine("YUL")?.view(CPT);
    let mut skin = fixture_skin()?;
    skin.add_id(
        IdKind::Altitude,
        view.descent.id.clone(),
        "altitude.png".into(),
    );
    let key = skin
        .id_key(IdKind::Altitude, &view.descent.id)
        .ok_or("altitude")?;
    let build_scene = |view: &CockpitView| {
        build(
            Input {
                view,
                choices: &[],
                steps: &[],
                marked: &[],
            },
            &SkinLayout(&skin),
        )
    };
    let scene = build_scene(&view);
    assert_eq!(element(&scene.descent, Anchor::AltitudeArtwork)?.art, key);
    assert_eq!(
        count(&scene.descent, |e| e.art == ArtKey::Retry),
        view.descent.steps.iter().filter(|s| s.retry).count()
    );
    assert!(
        element(&scene.descent, Anchor::Step(0))?
            .hint
            .contains("places first")
    );
    view.descent.steps.first_mut().ok_or("step")?.retry = false;
    let collected = build_scene(&view);
    assert!(
        !collected
            .descent
            .elements
            .iter()
            .any(|e| e.at == Anchor::StepRetry(0))
    );
    assert!(collected.descent.elements.iter().any(|e| e.art == key));
    view.descent.steps.first_mut().ok_or("step")?.altitude += 100;
    let updated = build_scene(&view);
    assert!(updated.descent.elements.iter().any(|e| e.art == key));
    Ok(())
}

#[test]
fn artwork_and_generated_fallbacks_are_selected_independently() -> Result<(), String> {
    let mut view = engine("YUL")?.view(CPT);
    view.scenario_id = "custom".to_owned();
    let scene = main_scene(&view, &[])?;
    assert_eq!(
        element(&scene.route, Anchor::ScenarioHeader)?.art,
        ArtKey::ScenarioHeader
    );
    assert_eq!(
        element(&scene.route, Anchor::ApproachArtwork)?.art,
        SkinLayout(&fixture_skin()?)
            .approach_art(&view.route.id)
            .ok_or("track")?
    );
    view.scenario_id = "YUL".to_owned();
    view.route.id = "custom".to_owned();
    let scene = main_scene(&view, &[])?;
    assert_eq!(
        element(&scene.route, Anchor::ScenarioArtwork)?.art,
        SkinLayout(&fixture_skin()?)
            .scenario_art(&view.scenario_id)
            .ok_or("header")?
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
fn custom_rules_ids_select_route_and_header_art_independently() -> Result<(), String> {
    use crate::ui::asset_paths::IdKind;

    let mut skin = fixture_skin()?;
    let mut view = engine("S00")?.view(CPT);
    view.route.id = "RVK".to_owned();
    view.scenario_id = "Custom scenario".to_owned();
    skin.add_id(IdKind::Approach, view.route.id.clone(), String::new());
    skin.add_id(IdKind::Scenario, view.scenario_id.clone(), String::new());
    let options = view.options(&[]);
    let scene = build(
        Input {
            view: &view,
            choices: &options,
            steps: &[],
            marked: &[],
        },
        &SkinLayout(&skin),
    );
    assert_eq!(
        Some(element(&scene.route, Anchor::ApproachArtwork)?.art),
        skin.id_key(IdKind::Approach, "RVK")
    );
    assert_eq!(
        Some(element(&scene.route, Anchor::ScenarioArtwork)?.art),
        skin.id_key(IdKind::Scenario, "Custom scenario")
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
        assert!(main.layout.get(window).is_some());
    }
    assert_eq!(initial.panel.elements.len(), 1);
    for slot in &view.panel.slots {
        let spot = element(main, Anchor::Slot(slot.id))?;
        assert_eq!(spot.art, ArtKey::RouteSpace);
        assert!(
            main.rect(spot)
                .ok_or("slot rect")?
                .inside(&main.layout.get(Anchor::Board).ok_or("board rect")?)
        );
    }
    let flap = SlotId::new(StationKind::Flaps, 2);
    assert_eq!(element(main, Anchor::Slot(flap))?.label, "");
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
    assert!(element(main, Anchor::SlotLight(gear)).is_err());
    assert_eq!(
        element(main, Anchor::SlotSwitch(gear, true))?.art,
        ArtKey::Switch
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
fn illustrated_spaces_keep_die_sized_hit_targets_after_selecting_a_die() -> Result<(), String> {
    use crate::ui::skin::ComponentKind;
    let mut skin = fixture_skin()?;
    skin.component_sizes
        .push((ComponentKind::Die, (53.0, 57.0)));
    for id in [
        "S00".to_owned(),
        scenario_with(ModuleTag::Fuel)?,
        scenario_with(ModuleTag::IcyRunway)?,
    ] {
        let view = placing(&id)?.view(CPT);
        let steps = [Step::Die(*view.hand.first().ok_or("die")?)];
        let choices = view.options(&steps);
        let scene = build(
            Input {
                view: &view,
                choices: &choices,
                steps: &steps,
                marked: &[],
            },
            &SkinLayout(&skin),
        );
        let mut playable = 0;
        for board in scene.boards() {
            for element in &board.elements {
                if matches!(element.at, Anchor::Slot(_)) && element.art == ArtKey::RouteSpace {
                    let rect = board.rect(element).ok_or("slot rectangle")?;
                    assert_eq!((rect.w, rect.h), (53.0, 57.0), "{id}: {:?}", element.at);
                    if element.click.is_some() {
                        assert_eq!(element.look, Look::Playable);
                        playable += 1;
                    }
                }
            }
        }
        assert!(playable > 0, "{id}: no playable spaces");
    }
    Ok(())
}

#[test]
fn generated_cards_and_dice_reflow_around_their_authored_sizes() -> Result<(), String> {
    use crate::ui::skin::ComponentKind;
    for size in [(306.0, 201.0), (600.0, 260.0), (100.0, 150.0)] {
        let mut skin = fixture_skin()?;
        skin.component_sizes = vec![
            (ComponentKind::AbilityCard, size),
            (ComponentKind::Die, (70.0, 65.0)),
        ];
        let mut view = placing("S00")?.view(CPT);
        view.abilities.in_play = AbilityId::ALL.to_vec();
        let scene = build(
            Input {
                view: &view,
                choices: &[],
                steps: &[],
                marked: &[],
            },
            &SkinLayout(&skin),
        );
        let cards = view
            .abilities
            .in_play
            .iter()
            .enumerate()
            .map(|(index, id)| {
                let card = scene
                    .modules
                    .elements
                    .iter()
                    .find(|e| e.art == ArtKey::Ability(*id))
                    .ok_or("card")?;
                let rect = scene.modules.rect(card).ok_or("card rectangle")?;
                let scale = (crate::ui::layout::CARD_DISPLAY_WIDTH / size.0)
                    .max(crate::ui::layout::CARD_DISPLAY_HEIGHT / size.1)
                    .max(1.0);
                assert_eq!((rect.w, rect.h), (size.0 * scale, size.1 * scale));
                assert!(
                    rect.inside(
                        &scene
                            .modules
                            .layout
                            .get(Anchor::Board)
                            .ok_or("modules bounds")?
                    )
                );
                for at in [Anchor::CardTitle(index), Anchor::CardDescription(index)] {
                    let text = element(&scene.modules, at)?;
                    assert!(
                        scene
                            .modules
                            .rect(text)
                            .ok_or("text rectangle")?
                            .inside(&rect),
                        "{size:?}: {at:?} outside {rect:?}"
                    );
                }
                Ok(rect)
            })
            .collect::<Result<Vec<_>, String>>()?;
        for (index, rect) in cards.iter().enumerate() {
            for next in cards.iter().skip(index + 1) {
                assert!(
                    rect.x + rect.w <= next.x
                        || next.x + next.w <= rect.x
                        || rect.y + rect.h <= next.y
                        || next.y + next.h <= rect.y,
                    "cards overlap: {rect:?}, {next:?}"
                );
            }
        }
        let dice = scene
            .hand
            .elements
            .iter()
            .filter(|e| matches!(e.at, Anchor::HandDie(_)))
            .map(|e| scene.hand.rect(e).ok_or("die rectangle"))
            .collect::<Result<Vec<_>, _>>()?;
        for pair in dice.windows(2) {
            let [left, right] = pair else {
                return Err("dice pair".into());
            };
            assert!(
                left.x + left.w < right.x,
                "dice overlap: {left:?}, {right:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn illustrated_board_keeps_printed_slots_and_lights_visible() -> Result<(), String> {
    let view = placing("S00")?.view(CPT);
    let skin = fixture_skin()?;
    let mut layout = SkinLayout(&skin).main(&view).ok_or("main")?;
    layout.artwork = Some(ArtKey::Plate(Board::Main));
    let die = *view.hand.first().ok_or("die")?;
    let steps = [Step::Die(die)];
    let choices = view.options(&steps);
    let board = super::boards::main(
        Input {
            view: &view,
            choices: &choices,
            steps: &steps,
            marked: &[],
        },
        layout,
        &view.panel,
    );
    let gear = SlotId::new(StationKind::Gear, 0);
    let spot = element(&board, Anchor::Slot(gear))?;
    assert_eq!(spot.art, ArtKey::RouteSpace);
    assert_eq!(spot.label, "");
    assert!(
        !board
            .elements
            .iter()
            .any(|e| e.at == Anchor::SlotLight(gear))
    );
    assert!(
        board
            .elements
            .iter()
            .any(|e| e.art == ArtKey::Switch && e.at == Anchor::SlotSwitch(gear, false))
    );
    Ok(())
}

#[test]
fn ice_brakes_uses_printed_indicator_covers_but_preserves_procedural_lights() -> Result<(), String>
{
    let view = placing(&scenario_with(ModuleTag::IcyRunway)?)?.view(CPT);
    let scene = main_scene(&view, &[])?;
    let main = scene.main.as_ref().ok_or("illustrated main")?;
    assert!(
        !main
            .elements
            .iter()
            .any(|e| matches!(e.art, ArtKey::MainLight(_)))
    );
    for index in 0..3 {
        let cover = element(main, Anchor::BrakeCover(index))?;
        assert_eq!(cover.art, ArtKey::BrakeCover);
        assert!(main.rect(cover).is_some());
        assert!(
            main.layout
                .get(Anchor::SlotLight(SlotId::new(StationKind::Brakes, index)))
                .is_none()
        );
    }
    let mut panel = view.panel.clone();
    panel
        .slots
        .retain(|slot| crate::ui::layout::main_station(slot.id.station));
    let procedural = super::boards::main(
        Input {
            view: &view,
            choices: &[],
            steps: &[],
            marked: &[],
        },
        CodeLayout::main_board(&view),
        &panel,
    );
    assert_eq!(
        count(&procedural, |e| matches!(e.art, ArtKey::MainLight(_))),
        10
    );
    for piece in &procedural.elements {
        assert!(procedural.rect(piece).is_some(), "{piece:?}");
    }
    Ok(())
}

#[test]
fn main_board_places_the_full_physical_token_supplies() -> Result<(), String> {
    let mut view = placing("S00")?.view(CPT);
    view.focus_tokens = 3;
    view.retry = 3;
    let many = main_scene(&view, &[])?;
    let main = many.main.as_ref().ok_or("no main board")?;
    for (count, anchor) in [
        (3, Anchor::FocusToken as fn(usize) -> Anchor),
        (3, Anchor::RetryToken as fn(usize) -> Anchor),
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
fn shared_trainee_size_matches_reserves_and_placed_tokens_without_changing_dice()
-> Result<(), String> {
    use crate::ui::skin::ComponentKind;
    let mut skin = fixture_skin()?;
    skin.component_sizes
        .push((ComponentKind::Trainee, (85.0, 85.0)));
    let slot = SlotId::new(StationKind::Attitude, 0);
    for plate in &mut skin.plates {
        for (anchor, bounds) in &mut plate.anchors {
            if *anchor == Anchor::Slot(slot)
                || matches!(anchor, Anchor::ModuleCell(ModuleTag::Trainee, _))
            {
                *bounds = (0.0, 0.0, 55.0, 55.0);
            }
        }
    }
    let mut view = placing(&scenario_with(ModuleTag::Trainee)?)?.view(CPT);
    let mut piece = glide_path_rules::Placed::new(CPT, 4);
    piece.trainee_token = true;
    view.panel
        .slots
        .iter_mut()
        .find(|s| s.id == slot)
        .ok_or("slot")?
        .occupant = Some(piece);
    let scene = build(
        Input {
            view: &view,
            choices: &[],
            steps: &[],
            marked: &[],
        },
        &SkinLayout(&skin),
    );
    for (board, expected_size) in [
        (scene.main.as_ref().ok_or("Main")?, 85.0),
        (scene.module_board(Board::Trainee).ok_or("Trainee")?, 85.0),
    ] {
        let tokens: Vec<_> = board
            .elements
            .iter()
            .filter(|e| matches!(e.art, ArtKey::TraineeToken(_)))
            .collect();
        assert!(
            !tokens.is_empty(),
            "no trainee tokens on {:?}",
            board.layout.board
        );
        for token in tokens {
            let base = board.layout.get(token.at).ok_or("base")?;
            let drawn = board.rect(token).ok_or("token")?;
            assert!((drawn.w - expected_size).abs() < 0.001);
            assert!((drawn.h - expected_size).abs() < 0.001);
            assert!((drawn.x + drawn.w / 2.0 - base.x - base.w / 2.0).abs() < 0.001);
            assert!((drawn.y + drawn.h / 2.0 - base.y - base.h / 2.0).abs() < 0.001);
            assert!(board.bounds().x <= drawn.x);
            assert!(board.bounds().y <= drawn.y);
        }
    }
    for die in scene
        .hand
        .elements
        .iter()
        .filter(|e| matches!(e.art, ArtKey::Die(..)))
    {
        assert_eq!(die.scale, 1.0);
        assert_eq!(scene.hand.rect(die).map(|r| (r.w, r.h)), Some((60.0, 60.0)));
    }
    assert!(scene.frame_bounds().x < 0.0);
    Ok(())
}

#[test]
fn fuel_leak_tokens_enlarge_and_markers_shrink_around_their_unchanged_spaces() -> Result<(), String>
{
    use crate::ui::skin::ComponentKind;
    let mut skin = fixture_skin()?;
    skin.component_sizes = vec![
        (ComponentKind::FuelLeak, (84.0, 84.0)),
        (ComponentKind::Fuel, (20.0, 30.0)),
    ];
    let mut view = engine(&scenario_with(ModuleTag::FuelLeak)?)?.view(CPT);
    view.modules.fuel.as_mut().ok_or("fuel")?.level = 0;
    let scene = build(
        Input {
            view: &view,
            choices: &[],
            steps: &[],
            marked: &[],
        },
        &SkinLayout(&skin),
    );
    let board = scene.module_board(Board::Fuel).ok_or("Fuel")?;
    for (art, size) in [
        (ArtKey::FuelLeakMarker, (84.0, 84.0)),
        (ArtKey::FuelMarker, (20.0, 30.0)),
    ] {
        let token = board
            .elements
            .iter()
            .find(|e| e.art == art)
            .ok_or("token")?;
        let base = board.layout.get(token.at).ok_or("base")?;
        let drawn = board.rect(token).ok_or("drawn")?;
        assert_eq!((drawn.w, drawn.h), size);
        assert!((drawn.x + drawn.w / 2.0 - base.x - base.w / 2.0).abs() < 0.001);
        assert!((drawn.y + drawn.h / 2.0 - base.y - base.h / 2.0).abs() < 0.001);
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
            assert!((top + cell.y - (scene.preview_height() + opening.y)).abs() < 0.01);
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
fn long_tracks_fit_above_the_frame_at_every_position() -> Result<(), String> {
    let mut view = engine("S00")?.view(CPT);
    let extra = view.route.segments.first().cloned().ok_or("segment")?;
    view.route.segments.extend(std::iter::repeat_n(extra, 16));
    let initial = scene_for(&view, &[]);
    let preview = initial.preview_height();
    assert!(preview > 4.0 * 76.0);
    for index in 0..view.route.segments.len() {
        view.route.current = index;
        view.descent.current = index.min(view.descent.steps.len() - 1);
        let scene = scene_for(&view, &[]);
        assert_eq!(scene.preview_height(), preview);
        for board in [Board::Route, Board::Descent] {
            let top = scene.track_top(board).ok_or("track top")?;
            let layout = if board == Board::Route {
                &scene.route.layout
            } else {
                &scene.descent.layout
            };
            let frame = scene.main.as_ref().unwrap_or(&scene.track_frame);
            assert!(top >= -0.01);
            assert!(
                top + layout.height
                    <= scene.preview_height()
                        + frame.layout.height
                        + scene.track_tail_height()
                        + 0.01
            );
        }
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
fn held_focus_tokens_are_clickable_only_when_an_adjustment_is_legal() -> Result<(), String> {
    let mut view = placing("S00")?.view(CPT);
    view.focus_tokens = 2;
    let options = choices([Step::Focus(0), Step::Focus(1)]);
    let scene = scene_with(&view, &options, &[], &[]);
    for index in 0..2 {
        assert_eq!(
            element(&scene.instruments, Anchor::FocusToken(index))?.click,
            Some(Click::Focus)
        );
    }
    let skin = fixture_skin()?;
    let scene = build(
        Input {
            view: &view,
            choices: &options,
            steps: &[],
            marked: &[],
        },
        &SkinLayout(&skin),
    );
    let main = scene.main.as_ref().ok_or("main board")?;
    assert_eq!(
        element(main, Anchor::FocusToken(0))?.click,
        Some(Click::Focus)
    );
    let options = choices([Step::Focus(0)]);
    let scene = scene_with(&view, &options, &[], &[]);
    assert_eq!(
        element(&scene.instruments, Anchor::FocusToken(0))?.click,
        None
    );
    assert_eq!(
        element(&scene.instruments, Anchor::FocusToken(2))?.click,
        None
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
    assert!((needle.turn - 50.0).abs() < f32::EPSILON);
    assert_eq!(needle.look, Look::Idle);
    view.tilt = -view.tuning.max_tilt - 1;
    let stalled = scene_for(&view, &[]);
    let needle = element(&stalled.instruments, Anchor::TiltNeedle)?;
    assert!(needle.turn < -50.0);
    assert_eq!(needle.look, Look::Disabled);
    Ok(())
}

#[test]
fn axis_rotation_uses_the_skin_step_not_the_rules_spin_limit() -> Result<(), String> {
    let mut skin = fixture_skin()?;
    let mut view = placing("S00")?.view(CPT);
    for (authored, step) in [(None, 25.0), (Some(27.5), 27.5)] {
        skin.plates
            .iter_mut()
            .find(|p| p.board == Board::Main)
            .ok_or("Main")?
            .axis_step = authored;
        for max in [2, 4] {
            view.tuning.max_tilt = max;
            for tilt in [-3, -1, 0, 1, 3] {
                view.tilt = tilt;
                let choices = view.options(&[]);
                let scene = build(
                    Input {
                        view: &view,
                        choices: &choices,
                        steps: &[],
                        marked: &[],
                    },
                    &SkinLayout(&skin),
                );
                assert_eq!(
                    element(scene.main.as_ref().ok_or("Main")?, Anchor::Axis)?.turn,
                    f32::from(tilt) * step
                );
            }
        }
    }
    Ok(())
}

#[test]
fn module_origins_position_scaled_active_boards_without_moving_their_local_controls()
-> Result<(), String> {
    let mut skin = fixture_skin()?;
    let no_modules = placing("S00")?.view(CPT);
    let before = main_scene(&no_modules, &[])?.frame_bounds();
    for (board, tag) in [
        (Board::Fuel, ModuleTag::Fuel),
        (Board::Trainee, ModuleTag::Trainee),
        (Board::Faults, ModuleTag::SystemFaults),
        (Board::Wind, ModuleTag::Wind),
    ] {
        skin.plates
            .iter_mut()
            .find(|p| p.board == Board::Main)
            .ok_or("Main")?
            .anchors
            .push((
                board.origin().ok_or("origin")?,
                (-1000.0, -2000.0, 1.0, 1.0),
            ));
        let plate = skin
            .plates
            .iter()
            .find(|p| p.board == board)
            .ok_or("module")?;
        skin.component_sizes
            .retain(|(kind, _)| *kind != crate::ui::skin::ComponentKind::Board(board));
        skin.component_sizes.push((
            crate::ui::skin::ComponentKind::Board(board),
            (plate.width * 0.4, plate.height * 0.4),
        ));
        let view = placing(&scenario_with(tag)?)?.view(CPT);
        let scene = build(
            Input {
                view: &view,
                choices: &[],
                steps: &[],
                marked: &[],
            },
            &SkinLayout(&skin),
        );
        let origin = scene.module_origin(board).ok_or("position")?;
        assert_eq!((origin.x, origin.y), (-1000.0, -2000.0));
        let module = scene.module_board(board).ok_or("active module")?;
        let plate = skin
            .plates
            .iter()
            .find(|p| p.board == board)
            .ok_or("plate")?;
        assert_eq!(module.layout.width, plate.width * 0.4);
        for (anchor, rect) in plate.layout().anchors() {
            let actual = module.layout.get(*anchor).ok_or("anchor")?;
            assert!((actual.x - rect.x * 0.4).abs() < 0.001);
            assert!((actual.y - rect.y * 0.4).abs() < 0.001);
        }
        let bounds = scene.frame_bounds();
        assert!(bounds.x <= origin.x && bounds.y <= origin.y + scene.preview_height());
        #[cfg(feature = "bevy")]
        assert!(scene.unplaced_module(board).is_none());
    }
    let inactive = build(
        Input {
            view: &no_modules,
            choices: &[],
            steps: &[],
            marked: &[],
        },
        &SkinLayout(&skin),
    );
    assert_eq!(inactive.frame_bounds(), before);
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
    let catalogue = Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
        .map_err(|e| e.to_string())?;
    let skin = fixture_skin()?;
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
    let catalogue = Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
        .map_err(|e| e.to_string())?;
    catalogue
        .scenarios()
        .into_iter()
        .find(|info| info.modules.contains(&tag))
        .map(|info| info.id)
        .ok_or_else(|| format!("no scenario has {tag:?}"))
}

#[test]
fn every_module_in_play_shows_on_the_modules_board() -> Result<(), String> {
    let catalogue = Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
        .map_err(|e| e.to_string())?;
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
    assert_eq!(card.look, Look::Playable);
    for anchor in [Anchor::CardTitle(0), Anchor::CardDescription(0)] {
        let text = element(&scene.modules, anchor)?;
        assert_eq!(text.click, Some(Click::Pick(0)));
        assert_eq!(text.look, Look::Idle);
    }
    let passive = element(&scene.modules, Anchor::Card(1))?;
    assert!(passive.hint.contains("always on"), "{}", passive.hint);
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
fn ability_card_text_preserves_paragraphs_and_wraps_within_them() -> Result<(), String> {
    let mut view = placing("S00")?.view(CPT);
    view.abilities.in_play = AbilityId::ALL.to_vec();
    let scene = scene_for(&view, &[]);
    let expected = [
        (
            "ANTICIPATION",
            "Each round, before placing their 1st die,\nthe First Player may choose to retry\none of their dice.",
        ),
        (
            "ADAPTATION",
            "Once per game, each player can\nturn on of their unplayed dice\nto its opposite face.",
        ),
        (
            "MASTERY",
            "If you play 2 dice with the same value on\nthe Thrust, immediately gain a Retry\ntoken (only if a token is available).",
        ),
        (
            "SYNCHRONISATION",
            "Once per round, if you have placed at least\none die on Landing Gear and one die on\nFlaps, the First Officer immediately rolls the\nTraffic die. They then place it on any empty\nspace on the Control Panel regardless\nof its colour, and apply its effect as if it\nwere a normal die.",
        ),
        (
            "WORKING TOGETHER",
            "Once per round, at any time, a player may place one of\ntheir dice onto this Skill. The other player MUST also place\none of their dice on this skill (if they have one available).\n\nThe players swap the values of\nthe 2 dice, then take them back.",
        ),
        (
            "CONTROL",
            "If you play 2 dice of the\nsame value on the Attitude,\nimmediately gain a Focus token\n(only if a token is available).",
        ),
    ];
    for (index, ability) in view.abilities.in_play.iter().enumerate() {
        let expected_index = AbilityId::ALL
            .iter()
            .position(|id| id == ability)
            .ok_or("ability")?;
        let (title, description) = expected.get(expected_index).ok_or("text")?;
        assert_eq!(
            element(&scene.modules, Anchor::CardTitle(index))?.label,
            *title
        );
        assert_eq!(
            element(&scene.modules, Anchor::CardDescription(index))?.label,
            description
                .split("\n\n")
                .map(|paragraph| paragraph.lines().collect::<Vec<_>>().join(" "))
                .collect::<Vec<_>>()
                .join("\n\n")
        );
    }
    Ok(())
}

#[test]
fn working_together_die_matches_the_offering_pilots_printed_space() -> Result<(), String> {
    use glide_path_rules::{Phase, Resume, Window};
    for by in [CPT, FO] {
        let mut view = placing("S00")?.view(by.partner());
        view.phase = Phase::Window {
            window: Window::WorkingTogether {
                by,
                die: DieId(0),
                value: 3,
                resume: Resume::Placement {
                    active: by,
                    retried: false,
                },
            },
            waiting: vec![by.partner()],
        };
        view.abilities.in_play = vec![AbilityId::WorkingTogether];
        let scene = main_scene(&view, &[])?;
        let card = scene.modules.layout.get(Anchor::Card(0)).ok_or("card")?;
        let offered = element(&scene.modules, Anchor::CardDie(0, by))?;
        let die = scene.modules.rect(offered).ok_or("die")?;
        let center_x = (die.x + die.w / 2.0 - card.x) / card.w;
        let center_y = (die.y + die.h / 2.0 - card.y) / card.h;
        let geometry = crate::ui::layout::CardLayout::for_ability(AbilityId::WorkingTogether);
        let (x, y) = if by == CPT {
            geometry.captain
        } else {
            geometry.first_officer
        };
        let expected_x = x / crate::ui::layout::CARD_DISPLAY_WIDTH;
        assert!((center_x - expected_x).abs() < 0.0001);
        assert!((center_y - y / crate::ui::layout::CARD_DISPLAY_HEIGHT).abs() < 0.0001);
        assert!((die.w / card.w - 92.0 / 522.0).abs() < 0.0001);
    }
    Ok(())
}

#[test]
fn abilities_stay_undimmed_until_their_response_window_resolves() -> Result<(), String> {
    use glide_path_rules::{Phase, Resume, Window};
    for window in [
        Window::WorkingTogether {
            by: CPT,
            die: DieId(0),
            value: 3,
            resume: Resume::Placement {
                active: CPT,
                retried: false,
            },
        },
        Window::Synchronisation { by: CPT, value: 3 },
    ] {
        let ability = window.ability();
        let mut view = placing("S00")?.view(FO);
        view.abilities.in_play = vec![ability, AbilityId::Anticipation];
        view.abilities.used_this_round = vec![ability, AbilityId::Anticipation];
        let resolved = view.phase.clone();
        view.phase = Phase::Window {
            window,
            waiting: vec![FO],
        };
        let active = scene_for(&view, &[]);
        for anchor in [
            Anchor::Card(0),
            Anchor::CardTitle(0),
            Anchor::CardDescription(0),
        ] {
            let element = element(&active.modules, anchor)?;
            assert_eq!(element.look, Look::Idle);
            assert!(element.hint.contains("in progress"));
        }
        assert_eq!(
            element(&active.modules, Anchor::Card(1))?.look,
            Look::Disabled
        );
        view.phase = resolved;
        let finished = scene_for(&view, &[]);
        assert_eq!(
            element(&finished.modules, Anchor::Card(0))?.look,
            Look::Disabled
        );
    }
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
    let offered = element(&scene.modules, Anchor::CardDie(0, CPT))?;
    assert_eq!(offered.art, ArtKey::Die(CPT, 3));
    assert_eq!(offered.label, "3");
    Ok(())
}
