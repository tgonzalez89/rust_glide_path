//! The rules of Glide Path, a cooperative dice-placement game about landing an airliner (see
//! `docs/rules.md`).
//!
//! [`GlidePath`] implements [`tabletop_core::Game`]: the engine owns it, and each pilot sees a
//! [`CockpitView`], which offers that pilot's legal actions one choice at a time
//! ([`tabletop_core::choice::ActionTree`]). Scenarios come from data files through the
//! [`Catalogue`].

mod data;
mod events;
mod flight;
mod game;
mod outcome;
mod panel;
mod state;
mod tuning;
mod types;
mod view;

pub use data::{
    Catalogue, DataError, ExtraTraffic, ModuleTag, ProfileDef, RouteDef, RouteEvent, Scenario,
    ScenarioDef, ScenarioInfo, SegmentDef, StepDef, Tier, Weather,
};
pub use events::Event;
pub use flight::{AltitudeStep, Descent, Route, Segment};
pub use game::{Action, GlidePath, Phase};
pub use outcome::{LossReason, Outcome, RuleError, WinFailure};
pub use panel::{Panel, Placed, Slot, focused};
pub use state::speed_to_advance;
pub use tuning::Tuning;
pub use types::{
    Die, DieId, MAX_FACE, MIN_FACE, Seat, SeatMap, SeatRule, SlotId, StationKind, ValueSet,
};
pub use view::{CockpitView, Step};
