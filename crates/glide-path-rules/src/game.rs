//! The round structure and the [`Game`] implementation.

use std::time::Duration;

use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};
use tabletop_core::{Ctx, Events, Game, Reversal, Setup, Status};

use crate::abilities::{Abilities, AbilityId, AbilityUse};
use crate::data::Scenario;
use crate::events::Event;
use crate::flight::{RouteEvent, Weather};
use crate::modules::FaultId;
use crate::outcome::{LossReason, Outcome, RuleError, WinFailure};
use crate::state::{Core, Flow, Fx};
use crate::types::{Die, DieId, Seat, SlotId, StationKind};
use crate::view::CockpitView;

/// What the game is waiting for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    /// The crew may talk; each pilot confirms they are ready.
    Briefing {
        /// Pilots who are ready.
        ready: Vec<Seat>,
    },
    /// Engine Out: each pilot sets one die aside for the round.
    SetAside {
        /// Who places first once both have.
        active: Seat,
        /// Pilots who did.
        done: Vec<Seat>,
    },
    /// Pilots take turns placing dice.
    Placement {
        /// Whose turn it is.
        active: Seat,
        /// The active pilot already spent a Retry token this turn.
        retried: bool,
    },
    /// A pilot may react out of turn (an ability allows it).
    Window {
        /// What may be done.
        window: Window,
        /// Who may still react.
        waiting: Vec<Seat>,
    },
    /// After a Retry token: each pilot chooses dice to reroll.
    Reroll {
        /// Whose turn it is once both have rerolled.
        active: Seat,
        /// Pilots who chose.
        done: Vec<Seat>,
    },
    /// The game is over.
    Finished(Outcome),
}

/// A chance to react out of turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Window {
    /// Cross-Check: after `by` placed on Gear or Flaps, the partner may place a die on Comms.
    CrossCheck {
        /// Whose turn it is.
        by: Seat,
    },
    /// Calm Voice: either pilot may cancel the fault just revealed.
    CalmVoice {
        /// The fault.
        fault: FaultId,
        /// Who places first this round.
        first: Seat,
    },
}

impl Window {
    /// The ability that opened it.
    #[must_use]
    pub const fn ability(self) -> AbilityId {
        match self {
            Self::CrossCheck { .. } => AbilityId::CrossCheck,
            Self::CalmVoice { .. } => AbilityId::CalmVoice,
        }
    }
}

/// An input from a pilot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    /// End the Briefing (both pilots).
    Ready,
    /// Place a die, changing its value by `focus` with Focus tokens (`|focus|` tokens).
    PlaceDie {
        /// Which die.
        die: DieId,
        /// Where.
        slot: SlotId,
        /// Net Focus adjustment.
        focus: i8,
    },
    /// Tower Liaison: place a die on Comms that clears traffic `value` segments ahead (one
    /// further than usual).
    PlaceFar {
        /// Which die.
        die: DieId,
        /// The Comms slot.
        slot: SlotId,
        /// Net Focus adjustment.
        focus: i8,
    },
    /// Trainee: put a die on your Training slot, then the next trainee token on `token_slot`.
    Train {
        /// The die for the Training slot.
        die: DieId,
        /// Where the token goes.
        token_slot: SlotId,
    },
    /// Spend a Retry token (the active pilot, before placing).
    SpendRetry,
    /// Reroll these dice (each pilot, after a Retry token; may be empty).
    SubmitReroll {
        /// The dice to reroll.
        dice: Vec<DieId>,
    },
    /// Engine Out: set this die aside for the round (each pilot).
    SetAside {
        /// The die.
        die: DieId,
    },
    /// Use a special ability.
    UseAbility(AbilityUse),
    /// Decline to react in a window.
    Pass,
}

/// A game of Glide Path: the complete state.
#[derive(Debug, Clone)]
pub struct GlidePath {
    pub(crate) core: Core,
    pub(crate) phase: Phase,
}

impl GlidePath {
    /// The current phase.
    #[must_use]
    pub const fn phase(&self) -> &Phase {
        &self.phase
    }

    /// The weather this round.
    fn weather(&self, weather: Weather) -> bool {
        self.core
            .descent
            .step()
            .is_some_and(|s| s.weather.contains(&weather))
    }

    fn ready(&mut self, seat: Seat, fx: &mut Fx<'_, '_>) -> Result<Flow, RuleError> {
        let Phase::Briefing { ready } = &mut self.phase else {
            return Err(RuleError::NotNow);
        };
        if ready.contains(&seat) {
            return Err(RuleError::AlreadyDone);
        }
        ready.push(seat);
        let all = ready.len() == Seat::ALL.len();
        fx.emit(Event::Ready { seat });
        if all {
            self.start_round(fx);
        }
        Ok(Ok(()))
    }

    /// After the Briefing: collect Retry, route events, roll (rules §5.1).
    fn start_round(&mut self, fx: &mut Fx<'_, '_>) {
        let Some(step) = self.core.descent.step().cloned() else {
            return;
        };
        let core = &mut self.core;
        if step.retry && core.retry_supply > 0 {
            core.retry_supply -= 1;
            core.retry += 1;
            fx.emit(Event::RetryCollected);
        }
        let here = core.route.here().cloned();
        for _ in 0..here.as_ref().map_or(0, |s| s.traffic_dice) {
            let roll = fx.roll();
            let target = (core.route.current + usize::from(roll - 1)).min(core.route.runway());
            let segment = match core.route.segments.get_mut(target) {
                Some(segment) if core.traffic_supply > 0 => {
                    segment.traffic += 1;
                    core.traffic_supply -= 1;
                    Some(target)
                }
                _ => None,
            };
            fx.emit(Event::TrafficRolled { roll, segment });
        }
        let revealed = if here.is_some_and(|s| s.has(RouteEvent::Fault)) {
            core.reveal_fault(fx)
        } else {
            None
        };
        self.roll(fx);
        fx.emit(Event::RoundStarted {
            round: self.core.round,
            first: step.first,
        });
        let calm = Seat::ALL
            .into_iter()
            .any(|seat| self.core.abilities.available(AbilityId::CalmVoice, seat));
        match revealed {
            Some(fault) if calm => self.open(
                Window::CalmVoice {
                    fault,
                    first: step.first,
                },
                Seat::ALL.to_vec(),
                fx,
            ),
            _ => self.after_roll(step.first, fx),
        }
    }

    /// Once the dice are rolled: Engine Out's set-aside step (with Low Visibility the die
    /// comes from the reserve, so there is nothing to choose), then placement.
    fn after_roll(&mut self, first: Seat, fx: &Fx<'_, '_>) {
        if self.core.modules.engine_out && !self.weather(Weather::LowVisibility) {
            self.phase = Phase::SetAside {
                active: first,
                done: Vec::new(),
            };
        } else {
            self.start_placement(first, fx);
        }
    }

    fn open(&mut self, window: Window, waiting: Vec<Seat>, fx: &mut Fx<'_, '_>) {
        fx.emit(Event::WindowOpened {
            ability: window.ability(),
            seats: waiting.clone(),
        });
        self.phase = Phase::Window { window, waiting };
    }

    /// Each pilot rolls their dice (rules §5.1, §8.10).
    fn roll(&mut self, fx: &mut Fx<'_, '_>) {
        let low_visibility = self.weather(Weather::LowVisibility);
        let core = &mut self.core;
        let dice = core.tuning.dice_per_seat;
        let in_hand = if low_visibility {
            core.tuning.low_visibility_hand.min(dice)
        } else {
            dice
        };
        for seat in Seat::ALL {
            let mut reserve = dice - in_hand;
            if low_visibility && core.modules.engine_out {
                reserve = reserve.saturating_sub(1);
            }
            *core.reserve.get_mut(seat) = reserve;
            let hand: Vec<Die> = (0..in_hand)
                .map(|id| Die {
                    id: DieId(id),
                    value: fx.roll(),
                })
                .collect();
            fx.private(
                seat,
                Event::DiceRolled {
                    seat,
                    dice: hand.clone(),
                },
            );
            *core.hands.get_mut(seat) = hand;
        }
    }

    fn start_placement(&mut self, active: Seat, fx: &Fx<'_, '_>) {
        self.core.placement_started = fx.ctx.now;
        self.phase = Phase::Placement {
            active,
            retried: false,
        };
    }

    fn set_aside(
        &mut self,
        seat: Seat,
        die: DieId,
        fx: &mut Fx<'_, '_>,
    ) -> Result<Flow, RuleError> {
        let Phase::SetAside { active, done } = &mut self.phase else {
            return Err(RuleError::NotNow);
        };
        if done.contains(&seat) {
            return Err(RuleError::AlreadyDone);
        }
        let hand = self.core.hands.get_mut(seat);
        if !hand.iter().any(|d| d.id == die) {
            return Err(RuleError::NoSuchDie(die));
        }
        hand.retain(|d| d.id != die);
        done.push(seat);
        let first = *active;
        let all = done.len() == Seat::ALL.len();
        fx.emit(Event::SetAside { seat });
        if all {
            self.start_placement(first, fx);
        }
        Ok(Ok(()))
    }

    fn active(&self, seat: Seat) -> Result<(), RuleError> {
        match self.phase {
            Phase::Placement { active, .. } if active == seat => Ok(()),
            _ => Err(RuleError::NotNow),
        }
    }

    fn place(
        &mut self,
        seat: Seat,
        placement: (DieId, SlotId, i8, bool),
        fx: &mut Fx<'_, '_>,
    ) -> Result<Flow, RuleError> {
        let slot = placement.1;
        if let Phase::Window {
            window: Window::CrossCheck { by },
            waiting,
        } = &self.phase
        {
            if !waiting.contains(&seat) {
                return Err(RuleError::NotNow);
            }
            if slot.station != StationKind::Comms {
                return Err(RuleError::CommsOnly);
            }
            let by = *by;
            if let Err(loss) = self.core.place(seat, placement, fx)? {
                return Ok(Err(loss));
            }
            self.core.abilities.spend(AbilityId::CrossCheck, seat);
            fx.emit(Event::AbilityUsed {
                seat,
                ability: AbilityId::CrossCheck,
            });
            self.after_placement(seat, fx);
            return Ok(self.next_turn(by, fx));
        }
        self.active(seat)?;
        if let Err(loss) = self.core.place(seat, placement, fx)? {
            return Ok(Err(loss));
        }
        self.after_placement(seat, fx);
        Ok(self.after_turn(seat, slot, fx))
    }

    /// After `seat`'s placement on `slot`: a Cross-Check window if Gear or Flaps got a die and
    /// the partner can use Comms, else the next turn.
    fn after_turn(&mut self, seat: Seat, slot: SlotId, fx: &mut Fx<'_, '_>) -> Flow {
        let partner = seat.partner();
        let cross_check = matches!(slot.station, StationKind::Gear | StationKind::Flaps)
            && self
                .core
                .abilities
                .available(AbilityId::CrossCheck, partner)
            && self.core.can_use_comms(partner);
        if cross_check {
            self.open(Window::CrossCheck { by: seat }, vec![partner], fx);
            return Ok(());
        }
        self.next_turn(seat, fx)
    }

    /// Decline a window.
    fn pass(&mut self, seat: Seat, fx: &mut Fx<'_, '_>) -> Result<Flow, RuleError> {
        let Phase::Window { window, waiting } = &mut self.phase else {
            return Err(RuleError::NotNow);
        };
        if !waiting.contains(&seat) {
            return Err(RuleError::NotNow);
        }
        waiting.retain(|s| *s != seat);
        let done = waiting.is_empty();
        let window = *window;
        fx.emit(Event::Passed { seat });
        if !done {
            return Ok(Ok(()));
        }
        Ok(match window {
            Window::CrossCheck { by } => self.next_turn(by, fx),
            Window::CalmVoice { first, .. } => {
                self.after_roll(first, fx);
                Ok(())
            }
        })
    }

    /// Use a special ability (rules §7).
    fn use_ability(
        &mut self,
        seat: Seat,
        using: AbilityUse,
        fx: &mut Fx<'_, '_>,
    ) -> Result<Flow, RuleError> {
        let ability = using.ability();
        if !self.core.abilities.available(ability, seat) {
            return Err(RuleError::NotAvailable(ability));
        }
        if let AbilityUse::CalmVoice = using {
            let Phase::Window {
                window: Window::CalmVoice { fault, first },
                waiting,
            } = &self.phase
            else {
                return Err(RuleError::NotNow);
            };
            if !waiting.contains(&seat) {
                return Err(RuleError::NotNow);
            }
            let (fault, first) = (*fault, *first);
            self.core.abilities.spend(ability, seat);
            fx.emit(Event::AbilityUsed { seat, ability });
            self.core.cancel_fault(fault, fx);
            self.after_roll(first, fx);
            return Ok(Ok(()));
        }
        self.active(seat)?;
        let core = &mut self.core;
        match using {
            AbilityUse::SteadyHands if core.panel.pair(StationKind::Attitude).is_none() => {
                core.abilities.armed.push(ability);
            }
            AbilityUse::FeatheredThrottle
                if core.panel.pair(StationKind::Thrust).is_none()
                    && !core.descent.is_final()
                    && !core.modules.engine_out =>
            {
                core.abilities.armed.push(ability);
            }
            AbilityUse::SecondLook { die } => {
                let target = core
                    .hands
                    .get_mut(seat)
                    .iter_mut()
                    .find(|d| d.id == die)
                    .ok_or(RuleError::NoSuchDie(die))?;
                target.value = fx.roll();
                let rerolled = vec![*target];
                fx.others(seat, Event::RerollCount { seat, count: 1 });
                fx.private(
                    seat,
                    Event::Rerolled {
                        seat,
                        dice: rerolled,
                    },
                );
            }
            AbilityUse::MirrorImage { die } => {
                let target = core
                    .hands
                    .get_mut(seat)
                    .iter_mut()
                    .find(|d| d.id == die)
                    .ok_or(RuleError::NoSuchDie(die))?;
                target.value = 7 - target.value;
                let turned = *target;
                fx.private(seat, Event::DieTurned { seat, die: turned });
            }
            _ => return Err(RuleError::NotNow),
        }
        core.abilities.spend(ability, seat);
        fx.emit(Event::AbilityUsed { seat, ability });
        Ok(Ok(()))
    }

    fn train(
        &mut self,
        seat: Seat,
        (die, token_slot): (DieId, SlotId),
        fx: &mut Fx<'_, '_>,
    ) -> Result<Flow, RuleError> {
        self.active(seat)?;
        if let Err(loss) = self.core.train(seat, die, token_slot, fx)? {
            return Ok(Err(loss));
        }
        self.after_placement(seat, fx);
        Ok(self.after_turn(seat, token_slot, fx))
    }

    /// Weather after a placement (rules §8.10): Turbulence rerolls the pilot's other dice;
    /// Low Visibility brings a reserve die (and with Turbulence too, rerolls the hand).
    fn after_placement(&mut self, seat: Seat, fx: &mut Fx<'_, '_>) {
        let turbulence = self.weather(Weather::Turbulence);
        let low_visibility = self.weather(Weather::LowVisibility);
        let core = &mut self.core;
        let mut rolled = Vec::new();
        if low_visibility {
            let reserve = core.reserve.get_mut(seat);
            if *reserve == 0 {
                return;
            }
            let id = DieId(core.tuning.dice_per_seat.saturating_sub(*reserve));
            *reserve -= 1;
            fx.emit(Event::ReserveDrawn { seat });
            let hand = core.hands.get_mut(seat);
            if turbulence {
                for die in hand.iter_mut() {
                    die.value = fx.roll();
                    rolled.push(*die);
                }
            }
            let die = Die {
                id,
                value: fx.roll(),
            };
            hand.push(die);
            rolled.push(die);
        } else if turbulence {
            for die in core.hands.get_mut(seat).iter_mut() {
                die.value = fx.roll();
                rolled.push(*die);
            }
        }
        if rolled.is_empty() {
            return;
        }
        fx.others(
            seat,
            Event::RerollCount {
                seat,
                count: rolled.len(),
            },
        );
        fx.private(seat, Event::Rerolled { seat, dice: rolled });
    }

    /// The partner's turn if they have dice, else the same pilot's, else the round ends.
    fn next_turn(&mut self, seat: Seat, fx: &mut Fx<'_, '_>) -> Flow {
        let has_dice = |seat| !self.core.hands.get(seat).is_empty();
        let next = [seat.partner(), seat].into_iter().find(|s| has_dice(*s));
        match next {
            Some(active) => {
                self.phase = Phase::Placement {
                    active,
                    retried: false,
                };
                Ok(())
            }
            None => self.end_round(fx),
        }
    }

    fn spend_retry(&mut self, seat: Seat, fx: &mut Fx<'_, '_>) -> Result<Flow, RuleError> {
        let Phase::Placement { active, retried } = self.phase else {
            return Err(RuleError::NotNow);
        };
        if active != seat {
            return Err(RuleError::NotNow);
        }
        if retried {
            return Err(RuleError::RetryAlreadySpent);
        }
        if self.core.retry == 0 {
            return Err(RuleError::NoRetry);
        }
        self.core.retry -= 1;
        fx.emit(Event::RetrySpent { seat });
        self.phase = Phase::Reroll {
            active,
            done: Vec::new(),
        };
        Ok(Ok(()))
    }

    fn reroll(
        &mut self,
        seat: Seat,
        dice: &[DieId],
        fx: &mut Fx<'_, '_>,
    ) -> Result<Flow, RuleError> {
        let Phase::Reroll { active, done } = &mut self.phase else {
            return Err(RuleError::NotNow);
        };
        if done.contains(&seat) {
            return Err(RuleError::AlreadyDone);
        }
        let hand = self.core.hands.get_mut(seat);
        for (index, id) in dice.iter().enumerate() {
            if dice.iter().take(index).any(|earlier| earlier == id) {
                return Err(RuleError::DuplicateDie(*id));
            }
            if !hand.iter().any(|d| d.id == *id) {
                return Err(RuleError::NoSuchDie(*id));
            }
        }
        let mut rerolled = Vec::new();
        for die in hand.iter_mut().filter(|d| dice.contains(&d.id)) {
            die.value = fx.roll();
            rerolled.push(*die);
        }
        done.push(seat);
        if done.len() == Seat::ALL.len() {
            self.phase = Phase::Placement {
                active: *active,
                retried: true,
            };
        }
        fx.others(
            seat,
            Event::RerollCount {
                seat,
                count: rerolled.len(),
            },
        );
        fx.private(
            seat,
            Event::Rerolled {
                seat,
                dice: rerolled,
            },
        );
        Ok(Ok(()))
    }

    /// The end of a round (rules §5.3), or of the game after the final round (§5.4).
    fn end_round(&mut self, fx: &mut Fx<'_, '_>) -> Flow {
        let core = &mut self.core;
        if !core.panel.filled(StationKind::Attitude) || !core.panel.filled(StationKind::Thrust) {
            return Err(LossReason::ControlsNeglected);
        }
        // Module steps: the Fuel penalty, then Engine Out's own advance (not in the final
        // round, whose speed counts as 0).
        if let Some(fuel) = &mut core.modules.fuel {
            let starved = !fuel.leak && !fuel.fed;
            fuel.fed = false;
            if starved {
                let penalty = core.tuning.fuel_penalty;
                core.burn(penalty, fx)?;
            }
        }
        if core.descent.is_final() {
            if core.modules.engine_out {
                core.final_speed = Some(0);
            }
            self.land(fx);
            return Ok(());
        }
        if core.modules.engine_out {
            core.advance(1, fx)?;
        }
        let silence = core
            .route
            .here()
            .is_some_and(|s| s.has(RouteEvent::RadioSilence));
        fx.emit(Event::RoundEnded { round: core.round });
        core.abilities.new_round();
        core.descent.current += 1;
        core.panel.clear();
        core.hands = crate::types::SeatMap::default();
        core.final_speed = None;
        if core.descent.is_final() && !core.route.at_runway() {
            return Err(LossReason::ShortLanding);
        }
        core.round = core.round.saturating_add(1);
        let round = core.round;
        let altitude = core.descent.step().map_or(0, |s| s.altitude);
        if silence {
            fx.emit(Event::BriefingSkipped { round, altitude });
            self.start_round(fx);
        } else {
            fx.emit(Event::BriefingStarted { round, altitude });
            self.phase = Phase::Briefing { ready: Vec::new() };
        }
        Ok(())
    }

    /// The end of the final round: landed, or a rough landing (rules §5.4).
    fn land(&mut self, fx: &mut Fx<'_, '_>) {
        let failures = self.landing_failures();
        let outcome = if failures.is_empty() {
            Outcome::Landed
        } else {
            Outcome::RoughLanding(failures)
        };
        self.finish(outcome, fx);
    }

    /// The landing conditions W1–W5 that fail.
    fn landing_failures(&self) -> Vec<WinFailure> {
        let core = &self.core;
        let mut failures = Vec::new();
        if core.route.traffic() > 0 {
            failures.push(WinFailure::TrafficRemaining);
        }
        if !core.panel.all_deployed(StationKind::Gear) {
            failures.push(WinFailure::GearNotDown);
        }
        if !core.panel.all_deployed(StationKind::Flaps) {
            failures.push(WinFailure::FlapsNotDeployed);
        }
        if core.tilt != 0 {
            failures.push(WinFailure::NotLevel { tilt: core.tilt });
        }
        let speed = core.final_speed.unwrap_or(u8::MAX);
        if speed > core.brake_rating {
            failures.push(WinFailure::TooFast {
                speed,
                brakes: core.brake_rating,
            });
        }
        if let Some(trainee) = &core.modules.trainee
            && !trainee.row.is_empty()
        {
            failures.push(WinFailure::TraineeTokensLeft {
                count: trainee.row.len(),
            });
        }
        if core.modules.icy.as_ref().is_some_and(|icy| !icy.done()) {
            failures.push(WinFailure::IcyLadderIncomplete);
        }
        failures
    }

    fn finish(&mut self, outcome: Outcome, fx: &mut Fx<'_, '_>) {
        fx.emit(Event::GameOver(outcome.clone()));
        self.phase = Phase::Finished(outcome);
    }

    /// Whether `action` would roll dice: weather rerolls, or the last die of a round followed
    /// by Radio Silence (the next round starts at once).
    fn rolls(&self, action: &Action) -> bool {
        if !matches!(
            action,
            Action::PlaceDie { .. } | Action::PlaceFar { .. } | Action::Train { .. }
        ) {
            return false;
        }
        let core = &self.core;
        let weather = core.descent.step().is_some_and(|s| !s.weather.is_empty());
        let dice: usize = Seat::ALL.iter().map(|s| core.hands.get(*s).len()).sum();
        let silence = core
            .route
            .here()
            .is_some_and(|s| s.has(RouteEvent::RadioSilence));
        weather || (dice <= 1 && silence)
    }
}

impl Game for GlidePath {
    type Seat = Seat;
    type Config = Scenario;
    type Action = Action;
    type Event = Event;
    type View = CockpitView;
    type Outcome = Outcome;
    type Error = RuleError;

    fn seats(_config: &Scenario) -> Result<Vec<Seat>, RuleError> {
        Ok(Seat::ALL.to_vec())
    }

    fn new(config: &Scenario, ctx: &mut Ctx<'_>) -> Result<Setup<Self>, RuleError> {
        let mut core = Core::new(config)?;
        if let Some(trainee) = &mut core.modules.trainee {
            trainee.row.shuffle(ctx.rng);
        }
        core.abilities = Abilities::deal(config.abilities, &config.chosen, ctx.rng);
        if core.abilities.has(AbilityId::SpareThermos) {
            core.focus = 1;
        }
        let mut fx = Fx::new(ctx);
        if !core.abilities.in_play.is_empty() {
            fx.emit(Event::AbilitiesDealt {
                abilities: core.abilities.in_play.clone(),
            });
        }
        fx.emit(Event::BriefingStarted {
            round: core.round,
            altitude: core.descent.step().map_or(0, |s| s.altitude),
        });
        Ok(Setup {
            state: Self {
                core,
                phase: Phase::Briefing { ready: Vec::new() },
            },
            events: fx.events,
        })
    }

    fn status(&self) -> Status<Seat, Outcome> {
        let waiting = |done: &[Seat]| {
            Seat::ALL
                .into_iter()
                .filter(|seat| !done.contains(seat))
                .collect()
        };
        match &self.phase {
            Phase::Briefing { ready } => Status::Awaiting(waiting(ready)),
            Phase::SetAside { done, .. } | Phase::Reroll { done, .. } => {
                Status::Awaiting(waiting(done))
            }
            Phase::Window { waiting, .. } => Status::Awaiting(waiting.clone()),
            Phase::Placement { active, .. } => Status::Awaiting(vec![*active]),
            Phase::Finished(outcome) => Status::Finished(outcome.clone()),
        }
    }

    fn apply(
        &mut self,
        seat: Seat,
        action: Action,
        ctx: &mut Ctx<'_>,
    ) -> Result<Events<Self>, RuleError> {
        let mut fx = Fx::new(ctx);
        let flow = match action {
            Action::Ready => self.ready(seat, &mut fx)?,
            Action::PlaceDie { die, slot, focus } => {
                self.place(seat, (die, slot, focus, false), &mut fx)?
            }
            Action::PlaceFar { die, slot, focus } => {
                self.place(seat, (die, slot, focus, true), &mut fx)?
            }
            Action::UseAbility(using) => self.use_ability(seat, using, &mut fx)?,
            Action::Pass => self.pass(seat, &mut fx)?,
            Action::Train { die, token_slot } => self.train(seat, (die, token_slot), &mut fx)?,
            Action::SpendRetry => self.spend_retry(seat, &mut fx)?,
            Action::SubmitReroll { dice } => self.reroll(seat, &dice, &mut fx)?,
            Action::SetAside { die } => self.set_aside(seat, die, &mut fx)?,
        };
        if let Err(reason) = flow {
            self.finish(Outcome::Lost(reason), &mut fx);
        }
        Ok(fx.events)
    }

    fn view(&self, seat: Seat) -> CockpitView {
        CockpitView::new(self, seat)
    }

    /// The round timer, during placement (Timer, rules §8.8).
    fn deadline(&self) -> Option<Duration> {
        let limit = self.core.modules.timer?;
        matches!(
            self.phase,
            Phase::Placement { .. }
                | Phase::Reroll { .. }
                | Phase::Window {
                    window: Window::CrossCheck { .. },
                    ..
                }
        )
        .then(|| self.core.placement_started.saturating_add(limit))
    }

    /// Time is up: unplaced dice are ignored and the round ends.
    fn on_timeout(&mut self, ctx: &mut Ctx<'_>) -> Events<Self> {
        let mut fx = Fx::new(ctx);
        if self.deadline().is_some() {
            fx.emit(Event::TimeUp);
            self.core.hands = crate::types::SeatMap::default();
            if let Err(reason) = self.end_round(&mut fx) {
                self.finish(Outcome::Lost(reason), &mut fx);
            }
        }
        fx.events
    }

    fn on_leave(&mut self, seat: Seat, ctx: &mut Ctx<'_>) -> Events<Self> {
        let mut fx = Fx::new(ctx);
        if !matches!(self.phase, Phase::Finished(_)) {
            fx.emit(Event::Left { seat });
            self.finish(Outcome::Lost(LossReason::CrewLeft), &mut fx);
        }
        fx.events
    }

    fn reversal(&self, _seat: Seat, action: &Action) -> Reversal {
        match action {
            // Starts the round (rolls), reveals new dice, or hides one.
            Action::Ready
            | Action::SubmitReroll { .. }
            | Action::SetAside { .. }
            | Action::UseAbility(AbilityUse::SecondLook { .. }) => Reversal::Never,
            _ if self.rolls(action) => Reversal::Never,
            // The partner saw it, so both pilots must agree.
            Action::PlaceDie { .. }
            | Action::PlaceFar { .. }
            | Action::Train { .. }
            | Action::SpendRetry
            | Action::UseAbility(_)
            | Action::Pass => Reversal::WithConsent,
        }
    }
}

#[cfg(test)]
mod tests {
    use tabletop_core::{Engine, EngineError};

    use super::*;
    use crate::state::testing::{core, ctx, hand, rng, scenario, segment};
    use crate::types::StationKind::{Attitude, Brakes, Comms, Flaps, Focus, Gear, Thrust};

    const CPT: Seat = Seat::Captain;
    const FO: Seat = Seat::FirstOfficer;

    fn slot(station: StationKind, index: u8) -> SlotId {
        SlotId::new(station, index)
    }

    /// A game in Placement with chosen hands.
    fn placing(game_core: Core, cpt: &[u8], fo: &[u8]) -> GlidePath {
        let mut game = GlidePath {
            core: game_core,
            phase: Phase::Placement {
                active: CPT,
                retried: false,
            },
        };
        hand(&mut game.core, CPT, cpt);
        hand(&mut game.core, FO, fo);
        game
    }

    fn act(
        game: &mut GlidePath,
        seat: Seat,
        action: Action,
    ) -> Result<Events<GlidePath>, RuleError> {
        let mut rng = rng();
        game.apply(seat, action, &mut ctx(&mut rng))
    }

    fn put(game: &mut GlidePath, seat: Seat, die: u8, at: SlotId) -> Result<(), RuleError> {
        act(
            game,
            seat,
            Action::PlaceDie {
                die: DieId(die),
                slot: at,
                focus: 0,
            },
        )
        .map(drop)
    }

    #[test]
    fn briefing_waits_for_both_then_rolls() -> Result<(), EngineError<RuleError>> {
        let scenario = scenario(vec![segment(0), segment(0)], 3);
        let (mut engine, _) = Engine::<GlidePath>::new(scenario, 1).map_err(EngineError::Rules)?;
        assert_eq!(engine.status(), Status::Awaiting(vec![CPT, FO]));
        engine.submit(FO, Action::Ready, Duration::ZERO)?;
        assert_eq!(engine.status(), Status::Awaiting(vec![CPT]));
        let events = engine.submit(CPT, Action::Ready, Duration::ZERO)?;
        assert!(
            events
                .iter()
                .any(|e| matches!(e.event, Event::DiceRolled { seat: CPT, .. }))
        );
        assert_eq!(engine.status(), Status::Awaiting(vec![CPT]));
        assert_eq!(engine.state().core.hands.get(FO).len(), 4);
        Ok(())
    }

    #[test]
    fn turns_alternate_and_skip_a_pilot_without_dice() -> Result<(), RuleError> {
        let mut game = placing(
            core(vec![segment(0), segment(0), segment(0)], 3),
            &[3, 3],
            &[3],
        );
        put(&mut game, CPT, 0, slot(Attitude, 0))?;
        assert!(matches!(game.phase, Phase::Placement { active: FO, .. }));
        put(&mut game, FO, 0, slot(Attitude, 1))?;
        // FO has no dice left: the Captain keeps playing.
        assert!(matches!(game.phase, Phase::Placement { active: CPT, .. }));
        assert_eq!(
            put(&mut game, FO, 0, slot(Thrust, 1)),
            Err(RuleError::NotNow)
        );
        Ok(())
    }

    #[test]
    fn retry_lets_both_pilots_reroll() -> Result<(), RuleError> {
        let mut game = placing(core(vec![segment(0), segment(0)], 3), &[1, 2], &[3]);
        assert_eq!(
            act(&mut game, CPT, Action::SpendRetry).err(),
            Some(RuleError::NoRetry)
        );
        game.core.retry = 1;
        act(&mut game, CPT, Action::SpendRetry)?;
        assert_eq!(game.status(), Status::Awaiting(vec![CPT, FO]));
        assert_eq!(
            act(
                &mut game,
                CPT,
                Action::SubmitReroll {
                    dice: vec![DieId(0), DieId(0)]
                }
            )
            .err(),
            Some(RuleError::DuplicateDie(DieId(0)))
        );
        let events = act(
            &mut game,
            CPT,
            Action::SubmitReroll {
                dice: vec![DieId(1)],
            },
        )?;
        assert!(
            events
                .iter()
                .any(|e| e.audience == tabletop_core::Audience::Only(CPT))
        );
        act(&mut game, FO, Action::SubmitReroll { dice: vec![] })?;
        assert!(matches!(
            game.phase,
            Phase::Placement {
                active: CPT,
                retried: true
            }
        ));
        assert_eq!(
            act(&mut game, CPT, Action::SpendRetry).err(),
            Some(RuleError::RetryAlreadySpent)
        );
        Ok(())
    }

    #[test]
    fn empty_controls_lose_at_the_end_of_the_round() -> Result<(), RuleError> {
        let mut game = placing(core(vec![segment(0), segment(0)], 3), &[3], &[3]);
        put(&mut game, CPT, 0, slot(Attitude, 0))?;
        put(&mut game, FO, 0, slot(Comms, 1))?;
        assert_eq!(
            game.phase,
            Phase::Finished(Outcome::Lost(LossReason::ControlsNeglected))
        );
        Ok(())
    }

    #[test]
    fn reaching_the_ground_short_of_the_runway_loses() -> Result<(), RuleError> {
        let mut game = placing(
            core(vec![segment(0), segment(0), segment(0)], 2),
            &[3, 1],
            &[3, 1],
        );
        put(&mut game, CPT, 0, slot(Attitude, 0))?;
        put(&mut game, FO, 0, slot(Attitude, 1))?;
        put(&mut game, CPT, 1, slot(Thrust, 0))?;
        // Speed 2: no advance.
        put(&mut game, FO, 1, slot(Thrust, 1))?;
        assert_eq!(
            game.phase,
            Phase::Finished(Outcome::Lost(LossReason::ShortLanding))
        );
        Ok(())
    }

    #[test]
    fn a_scripted_game_lands() -> Result<(), RuleError> {
        // Two segments, two rounds: fly to the runway in round 1, land in round 2.
        let mut game = placing(
            core(vec![segment(0), segment(0)], 2),
            &[3, 3, 1, 3],
            &[3, 2, 1, 2],
        );
        put(&mut game, CPT, 0, slot(Attitude, 0))?;
        put(&mut game, FO, 0, slot(Attitude, 1))?;
        put(&mut game, CPT, 1, slot(Thrust, 0))?;
        put(&mut game, FO, 1, slot(Thrust, 1))?; // speed 5: advance 1, at the runway
        put(&mut game, CPT, 2, slot(Gear, 0))?;
        put(&mut game, FO, 2, slot(Flaps, 0))?;
        put(&mut game, CPT, 3, slot(Gear, 1))?;
        put(&mut game, FO, 3, slot(Flaps, 1))?;
        assert_eq!(game.phase, Phase::Briefing { ready: vec![] });
        assert!(game.core.route.at_runway() && game.core.descent.is_final());

        act(&mut game, CPT, Action::Ready)?;
        act(&mut game, FO, Action::Ready)?;
        hand(&mut game.core, CPT, &[1, 1, 2, 6]);
        hand(&mut game.core, FO, &[1, 1, 3, 5]);
        put(&mut game, CPT, 0, slot(Attitude, 0))?;
        put(&mut game, FO, 0, slot(Attitude, 1))?;
        put(&mut game, CPT, 2, slot(Brakes, 0))?;
        put(&mut game, FO, 2, slot(Flaps, 2))?;
        put(&mut game, CPT, 3, slot(Gear, 2))?;
        put(&mut game, FO, 3, slot(Flaps, 3))?;
        put(&mut game, CPT, 1, slot(Thrust, 0))?;
        put(&mut game, FO, 1, slot(Thrust, 1))?; // final speed 2 <= brakes 2
        assert_eq!(game.phase, Phase::Finished(Outcome::Landed));
        Ok(())
    }

    #[test]
    fn a_rough_landing_reports_what_failed() -> Result<(), RuleError> {
        let mut game = placing(core(vec![segment(0), segment(1)], 2), &[3, 4], &[3, 4]);
        game.core.route.current = 1;
        game.core.descent.current = 1;
        put(&mut game, CPT, 0, slot(Attitude, 0))?;
        put(&mut game, FO, 0, slot(Attitude, 1))?;
        put(&mut game, CPT, 1, slot(Thrust, 0))?;
        put(&mut game, FO, 1, slot(Thrust, 1))?;
        let Phase::Finished(Outcome::RoughLanding(failures)) = &game.phase else {
            return Err(RuleError::Internal("expected a rough landing"));
        };
        assert!(failures.contains(&WinFailure::TrafficRemaining));
        assert!(failures.contains(&WinFailure::GearNotDown));
        assert!(failures.contains(&WinFailure::TooFast {
            speed: 8,
            brakes: 0
        }));
        Ok(())
    }

    #[test]
    fn leaving_loses_and_focus_slots_take_anything() -> Result<(), RuleError> {
        let mut game = placing(core(vec![segment(0), segment(0)], 3), &[6], &[1]);
        put(&mut game, CPT, 0, slot(Focus, 0))?;
        let mut rng = rng();
        let events = game.on_leave(FO, &mut ctx(&mut rng));
        assert!(events.iter().any(|e| e.event == Event::Left { seat: FO }));
        assert_eq!(
            game.phase,
            Phase::Finished(Outcome::Lost(LossReason::CrewLeft))
        );
        Ok(())
    }

    #[test]
    fn takebacks_need_consent_and_rolls_cannot_be_taken_back() {
        let game = placing(core(vec![segment(0), segment(0)], 3), &[1], &[1]);
        assert_eq!(game.reversal(CPT, &Action::Ready), Reversal::Never);
        assert_eq!(
            game.reversal(
                CPT,
                &Action::PlaceDie {
                    die: DieId(0),
                    slot: slot(Comms, 0),
                    focus: 0
                }
            ),
            Reversal::WithConsent
        );
    }
}
