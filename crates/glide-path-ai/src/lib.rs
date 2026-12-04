//! Computer pilots for Glide Path.
//!
//! [`ais`] lists them for menus and saves (by [`AiProfile::id`]); [`default_ai`] is the one
//! used when none is chosen, for example to take over from a pilot who left a network game.
//! They only ever see their own seat's [`CockpitView`](glide_path_rules::CockpitView).

mod heuristic;
mod play;
mod weights;

use glide_path_rules::GlidePath;
use tabletop_session::{AiProfile, RandomStrategy};

pub use heuristic::Heuristic;
pub use play::{in_parallel, play};
pub use weights::Weights;

/// Picks a random legal action (the view offers only legal ones).
const RANDOM: AiProfile<GlidePath> = AiProfile {
    id: "random",
    name: "Random",
    make: || Box::new(RandomStrategy::new(rand::random())),
};

/// Scores every legal action from its own view: keeps the controls filled, the plane level
/// and on pace, clears traffic and deploys the gear and flaps.
const STEADY: AiProfile<GlidePath> = AiProfile {
    id: "steady",
    name: "Steady",
    make: || Box::new(Heuristic::new(rand::random())),
};

/// The computer pilots, weakest first.
#[must_use]
pub fn ais() -> &'static [AiProfile<GlidePath>] {
    const AIS: &[AiProfile<GlidePath>] = &[RANDOM, STEADY];
    AIS
}

/// The computer pilot used when none is chosen.
#[must_use]
pub const fn default_ai() -> AiProfile<GlidePath> {
    STEADY
}
