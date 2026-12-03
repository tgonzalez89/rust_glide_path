//! Computer pilots for Glide Path.
//!
//! [`ais`] lists them for menus and saves (by [`AiProfile::id`]); [`default_ai`] is the one
//! used when none is chosen, for example to take over from a pilot who left a network game.
//! They only ever see their own seat's [`CockpitView`](glide_path_rules::CockpitView).

use glide_path_rules::GlidePath;
use tabletop_session::{AiProfile, RandomStrategy};

/// Picks a random legal action (the view offers only legal ones).
const RANDOM: AiProfile<GlidePath> = AiProfile {
    id: "random",
    name: "Random",
    make: || Box::new(RandomStrategy::new(rand::random())),
};

/// The computer pilots, weakest first.
#[must_use]
pub fn ais() -> &'static [AiProfile<GlidePath>] {
    const AIS: &[AiProfile<GlidePath>] = &[RANDOM];
    AIS
}

/// The computer pilot used when none is chosen.
#[must_use]
pub const fn default_ai() -> AiProfile<GlidePath> {
    RANDOM
}
