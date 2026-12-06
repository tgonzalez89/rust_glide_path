//! Warnings before a move: whether it would lose the game, leave the pilot too few dice for
//! their empty controls, or (in the final round) make the landing impossible.

use std::fmt;
use std::time::Duration;

use rand::SeedableRng;
use tabletop_core::{Ctx, Game, GameRng};

use crate::game::{Action, GlidePath, Phase};
use crate::modules::Trainee;
use crate::outcome::{Outcome, WinFailure};
use crate::panel::Slot;
use crate::state::Core;
use crate::types::{Die, DieId, MIN_FACE, Seat, SeatMap, SeatRule, SlotId, StationKind};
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
    /// Final round: landing conditions that can no longer be met, whatever the crew does.
    Dooms(Vec<WinFailure>),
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
            Self::Dooms(failures) => {
                let failures: Vec<String> = failures.iter().map(ToString::to_string).collect();
                write!(
                    f,
                    "the landing can no longer succeed: {}",
                    failures.join("; ")
                )
            }
        }
    }
}

impl CockpitView {
    /// Whether `action` (one of this pilot's) would lose the game, leave them too few dice
    /// for their empty Attitude and Thrust slots, or (final round) make a landing condition
    /// impossible. Never a false alarm, from this view alone: a move either resolves from what
    /// is on the panel, or ends the round with the partner's hand empty; the landing check
    /// counts dice and slots, never the partner's hidden values.
    #[must_use]
    pub fn danger(&self, action: &Action) -> Option<Danger> {
        let filled = match action {
            Action::PlaceDie { slot, .. } => Some(*slot),
            Action::Train { token_slot, .. } => Some(*token_slot),
            _ => return None,
        };
        let after = self.try_out(action)?;
        if let Phase::Finished(outcome) = &after.phase {
            return (!outcome.is_win()).then(|| Danger::Ends(outcome.clone()));
        }
        // An extra Traffic die may fill a mandatory space or another landing requirement.
        if after
            .core
            .abilities
            .available(crate::AbilityId::Synchronisation, Seat::FirstOfficer)
            || matches!(
                after.phase,
                Phase::Window {
                    window: crate::Window::Synchronisation { .. },
                    ..
                }
            )
        {
            return None;
        }
        let open: Vec<StationKind> = [StationKind::Attitude, StationKind::Thrust]
            .into_iter()
            .flat_map(|station| self.panel.station(station))
            .filter(|s| !s.blocked && s.occupant.is_none() && s.seat.allows(self.me))
            .filter(|s| Some(s.id) != filled)
            .map(|s| s.id.station)
            .collect();
        let left = (self.hand.len() + usize::from(self.reserve))
            .saturating_sub(1 + usize::from(self.modules.engine_out));
        if left < open.len() {
            return Some(Danger::Strands { open, left });
        }
        let failures = doomed(&after);
        (!failures.is_empty()).then_some(Danger::Dooms(failures))
    }

    /// The game after `action` (`None` if it is refused).
    fn try_out(&self, action: &Action) -> Option<GlidePath> {
        let mut game = GlidePath::from_view(self);
        let mut rng = GameRng::seed_from_u64(0);
        let mut ctx = Ctx {
            rng: &mut rng,
            now: Duration::ZERO,
        };
        game.apply(self.me, action.clone(), &mut ctx).ok()?;
        Some(game)
    }
}

/// One die a pilot must still place, and what for (`None`: a control).
type Need = (Seat, Option<WinFailure>);

/// The landing conditions that can no longer be met in this final round, whatever the crew
/// does: a tilt that cannot change any more, a speed above every brake rating still within
/// reach, or more left to do than the dice and free slots allow. Counts only: dice values are
/// not considered (so a lost landing may go unnoticed, but a possible one is never called lost).
fn doomed(game: &GlidePath) -> Vec<WinFailure> {
    let core = &game.core;
    if !core.descent.is_final() {
        return Vec::new();
    }
    let mut failures = Vec::new();
    if core.tilt != 0 && core.panel.pair(StationKind::Attitude).is_some() {
        failures.push(WinFailure::NotLevel { tilt: core.tilt });
    }
    let needs = needs(core, &mut failures);
    let dice = |seat: Seat| core.placements_left(seat);
    let fixed = |seat: Seat| needs.iter().filter(|(s, _)| *s == seat).count();
    for seat in Seat::ALL {
        if dice(seat) < fixed(seat) {
            let short = needs.iter().filter(|(s, _)| *s == seat);
            failures.extend(short.filter_map(|(_, why)| *why));
        }
    }
    // Each token needs a free Comms slot and a die its pilot can spare.
    let comms = |seat: Seat| {
        let slots = core
            .panel
            .station(StationKind::Comms)
            .filter(|s| open(s) && s.seat == SeatRule::Only(seat))
            .count();
        slots.min(dice(seat).saturating_sub(fixed(seat)))
    };
    let traffic = usize::try_from(core.route.traffic()).unwrap_or(usize::MAX);
    if traffic > comms(Seat::Captain) + comms(Seat::FirstOfficer) {
        failures.push(WinFailure::TrafficRemaining);
    }
    if let Some(trainee) = &core.modules.trainee {
        // Each token needs a pilot's free Training slot and a die to train with (the token
        // then fills a slot in the die's place).
        let room = Seat::ALL
            .into_iter()
            .filter(|seat| dice(*seat) > 0)
            .filter(|seat| core.panel.slot(Trainee::slot(*seat)).is_some_and(open))
            .count();
        if trainee.row.len() > room {
            let count = trainee.row.len();
            failures.push(WinFailure::TraineeTokensLeft { count });
        }
    }
    let mut unique = Vec::new();
    for failure in failures {
        if !unique.contains(&failure) {
            unique.push(failure);
        }
    }
    unique
}

/// Whether a die may still go on `slot` this round.
const fn open(slot: &Slot) -> bool {
    !slot.blocked && slot.occupant.is_none()
}

/// The dice each pilot must still place to land: the empty controls, the Gear and Flaps still
/// up, the icy rungs, and the brakes the speed needs. Conditions no die can fix any more go to
/// `failures`.
fn needs(core: &Core, failures: &mut Vec<WinFailure>) -> Vec<Need> {
    let mut needs = Vec::new();
    let mut need = |slot: &Slot, why: Option<WinFailure>| {
        if let SeatRule::Only(seat) = slot.seat {
            needs.push((seat, why));
        }
    };
    for slot in [StationKind::Attitude, StationKind::Thrust]
        .into_iter()
        .flat_map(|station| core.panel.station(station))
        .filter(|s| open(s))
    {
        need(slot, None);
    }
    for (station, why) in [
        (StationKind::Gear, WinFailure::GearNotDown),
        (StationKind::Flaps, WinFailure::FlapsNotDeployed),
    ] {
        for slot in core
            .panel
            .station(station)
            .filter(|s| !s.blocked && !s.deployed)
        {
            if slot.occupant.is_some() {
                // A die with no effect (a fault) holds the slot for the rest of the round.
                failures.push(why);
            } else {
                need(slot, Some(why));
            }
        }
    }
    if let Some(icy) = &core.modules.icy {
        for rung in icy.completed..icy.rungs.len() {
            for half in [2 * rung, 2 * rung + 1] {
                let index = u8::try_from(half).unwrap_or(u8::MAX);
                let slot = core.panel.slot(SlotId::new(StationKind::IcyRung, index));
                if let Some(slot) = slot.filter(|s| open(s)) {
                    need(slot, Some(WinFailure::IcyLadderIncomplete));
                }
            }
        }
    }
    let Some(speed) = core.final_speed.filter(|speed| {
        *speed > core.brake_rating || (core.modules.icy.is_some() && *speed == core.brake_rating)
    }) else {
        return needs;
    };
    let too_fast = WinFailure::TooFast {
        speed,
        brakes: core.brake_rating,
    };
    if let Some(icy) = &core.modules.icy {
        // The finished ladder (needed anyway) gives the final rating.
        if speed >= icy.final_rating {
            failures.push(too_fast);
        }
        return needs;
    }
    let brakes: Vec<&Slot> = core
        .panel
        .station(StationKind::Brakes)
        .filter(|s| !s.blocked && !s.deployed)
        .collect();
    match brakes
        .iter()
        .position(|s| s.values.values().max().unwrap_or(0) >= speed)
    {
        Some(last) => {
            for slot in brakes.iter().take(last + 1) {
                need(slot, Some(too_fast));
            }
        }
        None => failures.push(too_fast),
    }
    needs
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
                scenario_id: view.scenario_id.clone(),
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
    use crate::testing::{CPT, FO, clear, core, placing, put, segment, slot};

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
        Ok(())
    }

    #[test]
    fn engine_out_unused_die_cannot_save_an_empty_control() -> Result<(), crate::outcome::RuleError>
    {
        let mut scenario = crate::testing::scenario(clear(3), 3);
        scenario.modules.push(crate::data::ModuleTag::EngineOut);
        let mut game = placing(Core::new(&scenario)?, &[3, 1, 1, 1], &[3, 1]);
        put(&mut game, CPT, 0, slot(StationKind::Attitude, 0))?;
        let view = game.view(FO);
        assert_eq!(
            view.danger(&Action::PlaceDie {
                die: DieId(1),
                slot: slot(StationKind::Comms, 1),
                focus: 0,
            }),
            Some(Danger::Strands {
                open: vec![StationKind::Attitude],
                left: 0,
            })
        );
        Ok(())
    }

    /// The final round at the runway with the Gear and Flaps down (and `up` Flaps still up),
    /// the first brake on, and `traffic` tokens on the runway; the Captain's first die is
    /// on `first`.
    fn landing(
        cpt: &[u8],
        fo: &[u8],
        up: usize,
        traffic: u8,
        first: StationKind,
    ) -> Result<GlidePath, crate::outcome::RuleError> {
        let mut state = core(vec![segment(0), segment(traffic)], 2);
        state.route.current = 1;
        state.descent.current = 1;
        let flaps = state.panel.station(StationKind::Flaps).count();
        for s in &mut state.panel.slots {
            s.deployed = match s.id.station {
                StationKind::Gear => true,
                StationKind::Flaps => usize::from(s.id.index) < flaps - up,
                StationKind::Brakes => s.id.index == 0,
                _ => false,
            };
        }
        state.brake_rating = 2;
        let mut game = placing(state, cpt, fo);
        put(&mut game, CPT, 0, slot(first, 0))?;
        Ok(game)
    }

    #[test]
    fn a_final_tilt_dooms_the_landing() -> Result<(), crate::outcome::RuleError> {
        let game = landing(&[3, 2, 4, 6], &[4, 3, 1, 1], 0, 0, StationKind::Attitude)?;
        let view = game.view(FO);
        assert_eq!(
            view.danger(&place(0, StationKind::Attitude)),
            Some(Danger::Dooms(vec![WinFailure::NotLevel { tilt: 1 }]))
        );
        assert_eq!(view.danger(&place(1, StationKind::Attitude)), None);
        Ok(())
    }

    #[test]
    fn a_speed_no_brake_can_reach_dooms_the_landing() -> Result<(), crate::outcome::RuleError> {
        let game = landing(&[3, 4, 6, 1], &[4, 3, 1, 1], 0, 0, StationKind::Thrust)?;
        let view = game.view(FO);
        let too_fast = WinFailure::TooFast {
            speed: 7,
            brakes: 2,
        };
        assert_eq!(
            view.danger(&place(0, StationKind::Thrust)),
            Some(Danger::Dooms(vec![too_fast]))
        );
        // Speed 6: the Captain's three dice can still cover Attitude and brakes 4 and 6.
        assert_eq!(view.danger(&place(1, StationKind::Thrust)), None);
        Ok(())
    }

    #[test]
    fn too_few_dice_or_comms_slots_doom_the_landing() -> Result<(), crate::outcome::RuleError> {
        // Two Flaps up: the First Officer's four dice are all needed.
        let game = landing(&[3, 3, 1, 1], &[3, 3, 2, 3], 2, 0, StationKind::Attitude)?;
        let view = game.view(FO);
        assert_eq!(
            view.danger(&place(2, StationKind::Comms)),
            Some(Danger::Dooms(vec![WinFailure::FlapsNotDeployed]))
        );
        assert_eq!(view.danger(&place(0, StationKind::Attitude)), None);
        // Four tokens, three Comms slots.
        let game = landing(&[3, 3, 1, 1], &[3, 3, 1, 1], 0, 4, StationKind::Attitude)?;
        assert_eq!(
            game.view(FO).danger(&place(0, StationKind::Attitude)),
            Some(Danger::Dooms(vec![WinFailure::TrafficRemaining]))
        );
        Ok(())
    }
}
