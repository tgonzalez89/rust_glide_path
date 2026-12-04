//! Warnings before a move: whether it would lose the game, or leave the pilot too few dice
//! for their empty controls.

use std::fmt;
use std::time::Duration;

use rand::SeedableRng;
use tabletop_core::{Ctx, Game, GameRng};

use crate::game::{Action, GlidePath, Phase};
use crate::outcome::Outcome;
use crate::state::Core;
use crate::types::{Die, DieId, MIN_FACE, SeatMap, StationKind};
use crate::view::CockpitView;

/// Why a move is risky, found before it is made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Danger {
    /// The move ends the game without a safe landing.
    Ends(Outcome),
    /// Afterwards the pilot has too few dice left to fill their empty controls, so the
    /// round would be lost.
    Strands {
        /// The empty controls.
        open: Vec<StationKind>,
        /// The dice the pilot would have left for them.
        left: usize,
    },
}

impl fmt::Display for Danger {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ends(Outcome::Lost(reason)) => write!(f, "this loses the game: {reason}"),
            Self::Ends(Outcome::RoughLanding(failures)) => {
                let failures: Vec<String> = failures.iter().map(ToString::to_string).collect();
                write!(f, "the landing fails: {}", failures.join("; "))
            }
            Self::Ends(Outcome::Landed) => f.write_str("this lands the plane"),
            Self::Strands { open, left } => {
                let open: Vec<String> = open.iter().map(ToString::to_string).collect();
                let dice = if *left == 1 { "die" } else { "dice" };
                write!(
                    f,
                    "you would have {left} {dice} left for {}: an empty control loses the round",
                    open.join(" and ")
                )
            }
        }
    }
}

impl CockpitView {
    /// Whether `action` (one of this pilot's) would lose the game, or leave them too few dice
    /// for their empty Attitude and Thrust slots. Exact, from this view alone: a move either
    /// resolves from what is on the panel, or ends the round with the partner's hand empty.
    #[must_use]
    pub fn danger(&self, action: &Action) -> Option<Danger> {
        let filled = match action {
            Action::PlaceDie { slot, .. } | Action::PlaceFar { slot, .. } => Some(*slot),
            Action::Train { token_slot, .. } => Some(*token_slot),
            Action::SetAside { .. } => None,
            _ => return None,
        };
        if let Some(outcome) = self.try_out(action)
            && !outcome.is_win()
        {
            return Some(Danger::Ends(outcome));
        }
        let open: Vec<StationKind> = [StationKind::Attitude, StationKind::Thrust]
            .into_iter()
            .flat_map(|station| self.panel.station(station))
            .filter(|s| !s.blocked && s.occupant.is_none() && s.seat.allows(self.me))
            .filter(|s| Some(s.id) != filled)
            .map(|s| s.id.station)
            .collect();
        let left = (self.hand.len() + usize::from(self.reserve)).saturating_sub(1);
        (left < open.len()).then_some(Danger::Strands { open, left })
    }

    /// The outcome if `action` ends the game.
    fn try_out(&self, action: &Action) -> Option<Outcome> {
        let mut game = GlidePath::from_view(self);
        let mut rng = GameRng::seed_from_u64(0);
        let mut ctx = Ctx {
            rng: &mut rng,
            now: Duration::ZERO,
        };
        game.apply(self.me, action.clone(), &mut ctx).ok()?;
        match game.phase {
            Phase::Finished(outcome) => Some(outcome),
            _ => None,
        }
    }
}

impl GlidePath {
    /// A game that agrees with `view` on everything public and on the viewer's dice; the
    /// partner's dice are stand-ins.
    fn from_view(view: &CockpitView) -> Self {
        let mut hands = SeatMap::<Vec<Die>>::default();
        hands.get_mut(view.me).clone_from(&view.hand);
        *hands.get_mut(view.me.partner()) = (0..view.partner_dice)
            .map(|n| Die {
                id: DieId(u8::try_from(n).unwrap_or(u8::MAX)),
                value: MIN_FACE,
            })
            .collect();
        let mut reserve = SeatMap::<u8>::default();
        *reserve.get_mut(view.me) = view.reserve;
        *reserve.get_mut(view.me.partner()) = view.partner_reserve;
        Self {
            core: Core {
                panel: view.panel.clone(),
                route: view.route.clone(),
                descent: view.descent.clone(),
                hands,
                reserve,
                tilt: view.tilt,
                low: view.low,
                high: view.high,
                brake_rating: view.brake_rating,
                focus: view.focus_tokens,
                retry: view.retry,
                retry_supply: view.retry_supply,
                traffic_supply: view.traffic_supply,
                final_speed: view.final_speed,
                round: view.round,
                modules: view.modules.clone(),
                abilities: view.abilities.clone(),
                placement_started: Duration::ZERO,
                tuning: view.tuning.clone(),
            },
            phase: view.phase.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use tabletop_core::Game;

    use super::*;
    use crate::outcome::LossReason;
    use crate::testing::{CPT, FO, clear, core, placing, put, slot};

    /// The First Officer places `die` on their slot of `station` (index 1).
    const fn place(die: u8, station: StationKind) -> Action {
        Action::PlaceDie {
            die: DieId(die),
            slot: slot(station, 1),
            focus: 0,
        }
    }

    #[test]
    fn a_move_that_stalls_the_plane_is_flagged() -> Result<(), crate::outcome::RuleError> {
        let mut state = core(clear(4), 3);
        state.tilt = 2;
        let mut game = placing(state, &[3, 1, 1, 1], &[5, 3, 1, 1]);
        put(&mut game, CPT, 0, slot(StationKind::Attitude, 0))?;
        let view = game.view(FO);
        assert_eq!(
            view.danger(&place(0, StationKind::Attitude)),
            Some(Danger::Ends(Outcome::Lost(LossReason::Stall)))
        );
        assert_eq!(view.danger(&place(1, StationKind::Attitude)), None);
        // The real game agrees, and the check left it untouched.
        assert_eq!(game.view(FO), view);
        Ok(())
    }

    #[test]
    fn a_move_that_leaves_a_control_empty_is_flagged() -> Result<(), crate::outcome::RuleError> {
        let mut game = placing(core(clear(4), 3), &[3, 3, 1, 1], &[4, 2]);
        put(&mut game, CPT, 0, slot(StationKind::Attitude, 0))?;
        let view = game.view(FO);
        assert_eq!(
            view.danger(&place(0, StationKind::Comms)),
            Some(Danger::Strands {
                open: vec![StationKind::Attitude, StationKind::Thrust],
                left: 1,
            })
        );
        assert_eq!(view.danger(&place(1, StationKind::Attitude)), None);
        assert_eq!(view.danger(&place(1, StationKind::Thrust)), None);
        assert_eq!(view.danger(&Action::Pass), None);
        Ok(())
    }
}
