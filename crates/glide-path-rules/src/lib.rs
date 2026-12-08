//! The rules of Glide Path, a cooperative dice-placement game about landing an airliner (see
//! `docs/rules.md`).
//!
//! [`GlidePath`] implements [`tabletop_core::Game`]: the engine owns it, and each pilot sees a
//! [`CockpitView`], which offers that pilot's legal actions one choice at a time
//! ([`tabletop_core::choice::ActionTree`]). Scenarios come from data files through the
//! [`Catalogue`].

/// The game's identifier, for saves.
pub const GAME_ID: &str = "glide-path";

/// The rules version. Bump it (and [`NETWORK_ID`]) when a rules change could make old games
/// play out differently: saves made under other rules are refused, and builds with different
/// rules can't play together.
pub const RULES_VERSION: u32 = 16;

/// The identifier sent in the network handshake: the game and its rules version, so only
/// builds with the same rules connect.
pub const NETWORK_ID: &str = "glide-path/16";

mod abilities;
#[cfg(test)]
mod ability_tests;
mod danger;
mod data;
mod events;
mod flight;
mod formulas;
mod game;
#[cfg(test)]
mod module_tests;
mod modules;
mod outcome;
mod panel;
mod placing;
mod state;
#[cfg(test)]
mod testing;
mod tuning;
mod types;
mod view;

pub use abilities::{Abilities, AbilityId, AbilityState, AbilityUse};
pub use danger::Danger;
pub use data::{
    Catalogue, DataError, ExtraTraffic, ModuleTag, ProfileDef, RouteDef, Scenario, ScenarioDef,
    ScenarioInfo, SegmentDef, StepDef, Tier,
};
pub use events::Event;
pub use flight::{AltitudeStep, Descent, Route, RouteEvent, Segment, TrafficMarker, Weather};
pub use formulas::{comms_reach, leak_burn, speed_to_advance, thrust_speed, tilt_change};
pub use game::{Action, GlidePath, Phase, Resume, Window};
pub use modules::{FaultId, Faults, Fuel, Icy, Modules, Trainee, Wind};
pub use outcome::{LossReason, Outcome, RuleError, WinFailure};
pub use panel::{Panel, Placed, Slot, focused};
pub use tuning::{FOCUS_TOKEN_LIMIT, RETRY_TOKEN_LIMIT, Tuning};
pub use types::{
    Die, DieId, MAX_FACE, MIN_FACE, Seat, SeatMap, SeatRule, SlotId, StationKind, ValueSet,
};
pub use view::{CockpitView, Step};
