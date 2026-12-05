//! Shared test helpers: states with chosen dice, games in Placement, acting as a seat.

use std::time::Duration;

use rand::SeedableRng;
use tabletop_core::{Ctx, Events, Game, GameRng};

use crate::data::{Scenario, Tier};
use crate::events::Event;
use crate::flight::{AltitudeStep, Descent, Route, Segment};
use crate::game::{Action, GlidePath, Phase};
use crate::outcome::RuleError;
use crate::state::Core;
use crate::tuning::Tuning;
use crate::types::{Die, DieId, Seat, SlotId, StationKind};

pub(crate) const CPT: Seat = Seat::Captain;
pub(crate) const FO: Seat = Seat::FirstOfficer;

/// Slot `index` of `station`.
pub(crate) const fn slot(station: StationKind, index: u8) -> SlotId {
    SlotId::new(station, index)
}

/// A segment with `traffic` tokens.
pub(crate) fn segment(traffic: u8) -> Segment {
    Segment {
        traffic,
        traffic_dice: 0,
        heading: None,
        events: Vec::new(),
    }
}

/// A scenario with these segments and `steps` descent steps (Captain first in each).
pub(crate) fn scenario(segments: Vec<Segment>, steps: usize) -> Scenario {
    Scenario {
        id: "T".to_owned(),
        name: "Test".to_owned(),
        tier: Tier::Routine,
        route: Route {
            id: "T".to_owned(),
            name: "Test".to_owned(),
            traffic_marker: crate::flight::TrafficMarker::Airplane,
            segments,
            current: 0,
        },
        descent: Descent {
            id: "T".to_owned(),
            name: "Test".to_owned(),
            steps: (0..steps)
                .map(|_| AltitudeStep {
                    altitude: 0,
                    first: Seat::Captain,
                    retry: false,
                    weather: Vec::new(),
                })
                .collect(),
            current: 0,
        },
        modules: Vec::new(),
        wind_reverse: false,
        late_clearance_offset: 1,
        abilities: 0,
        chosen: Vec::new(),
        tuning: Tuning::default(),
    }
}

/// The state for `scenario`, with no traffic outside the route.
pub(crate) fn core(segments: Vec<Segment>, steps: usize) -> Core {
    Core::new(&scenario(segments, steps)).unwrap_or_else(|_| unreachable_core())
}

#[expect(clippy::panic, reason = "test helper: the test scenario is valid")]
fn unreachable_core() -> Core {
    panic!("test scenario rejected")
}

/// Give `seat` dice with these values (ids from 0).
pub(crate) fn hand(core: &mut Core, seat: Seat, values: &[u8]) {
    *core.hands.get_mut(seat) = values
        .iter()
        .zip(0..)
        .map(|(&value, id)| Die {
            id: DieId(id),
            value,
        })
        .collect();
}

/// A fixed RNG for effects.
pub(crate) fn rng() -> GameRng {
    GameRng::seed_from_u64(7)
}

/// A context at time zero.
pub(crate) fn ctx(rng: &mut GameRng) -> Ctx<'_> {
    Ctx {
        rng,
        now: Duration::ZERO,
    }
}

/// `n` segments without traffic.
pub(crate) fn clear(n: usize) -> Vec<Segment> {
    (0..n).map(|_| segment(0)).collect()
}

/// A game in Placement (Captain first) with these hands.
pub(crate) fn placing(core: Core, cpt: &[u8], fo: &[u8]) -> GlidePath {
    let mut game = GlidePath {
        core,
        phase: Phase::Placement {
            active: CPT,
            retried: false,
        },
    };
    hand(&mut game.core, CPT, cpt);
    hand(&mut game.core, FO, fo);
    game
}

/// `seat` takes `action` at time `now`.
pub(crate) fn act_at(
    game: &mut GlidePath,
    seat: Seat,
    action: Action,
    now: Duration,
) -> Result<Events<GlidePath>, RuleError> {
    let mut rng = rng();
    game.apply(seat, action, &mut Ctx { rng: &mut rng, now })
}

/// `seat` takes `action`.
pub(crate) fn act(
    game: &mut GlidePath,
    seat: Seat,
    action: Action,
) -> Result<Events<GlidePath>, RuleError> {
    act_at(game, seat, action, Duration::ZERO)
}

/// `seat` places die `die` on `at`, without focus.
pub(crate) fn put(
    game: &mut GlidePath,
    seat: Seat,
    die: u8,
    at: SlotId,
) -> Result<Events<GlidePath>, RuleError> {
    act(
        game,
        seat,
        Action::PlaceDie {
            die: DieId(die),
            slot: at,
            focus: 0,
        },
    )
}

/// Whether `events` include `wanted`.
pub(crate) fn has(events: &Events<GlidePath>, wanted: &Event) -> bool {
    events.iter().any(|e| e.event == *wanted)
}
