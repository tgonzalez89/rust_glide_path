//! The round structure and the [`Game`] implementation.

mod abilities;
mod phase;
mod round;
#[cfg(test)]
mod tests;
mod turn;

use std::time::Duration;

use rand::seq::SliceRandom;
use tabletop_core::{Ctx, Events, Game, Reversal, Setup, Status};

use crate::abilities::{Abilities, AbilityId, AbilityUse};
use crate::data::Scenario;
use crate::events::Event;
use crate::flight::RouteEvent;
use crate::outcome::{LossReason, Outcome, RuleError};
use crate::state::{Core, Fx, Placement};
use crate::types::Seat;
use crate::view::CockpitView;

pub use phase::{Action, Phase, Resume, Window};

/// The most segments the plane moves in a round.
const MAX_ADVANCE: usize = 2;

/// A game of Glide Path: the complete state.
#[derive(Debug, Clone)]
pub struct GlidePath {
    pub(crate) core: Core,
    pub(crate) phase: Phase,
}

impl GlidePath {
    fn can_use_extra(&self, seat: Seat) -> bool {
        !self.core.hands.get(seat).is_empty()
            && (self.core.abilities.available(AbilityId::Adaptation, seat)
                || (self.core.abilities.available(AbilityId::Anticipation, seat)
                    && self
                        .core
                        .descent
                        .step()
                        .is_some_and(|step| step.first == seat)
                    && self.core.hands.get(seat).len() + usize::from(*self.core.reserve.get(seat))
                        == usize::from(self.core.tuning.dice_per_seat))
                || (self
                    .core
                    .abilities
                    .available(AbilityId::WorkingTogether, seat)
                    && !self.core.hands.get(seat.partner()).is_empty()))
    }

    /// The current phase.
    #[must_use]
    pub const fn phase(&self) -> &Phase {
        &self.phase
    }

    /// Whether `action` may roll dice: weather rerolls, or a round ending followed
    /// by Radio Silence (the next round starts at once). The die may move the plane first
    /// (Thrust, or Engine Out at the round's end), so any segment it could reach counts.
    fn rolls(&self, action: &Action) -> bool {
        let stalled = matches!(self.phase, Phase::Stalled { .. })
            || matches!(
                self.phase,
                Phase::Window {
                    window: Window::WorkingTogether {
                        resume: Resume::Stalled { .. },
                        ..
                    },
                    ..
                }
            );
        let may_end_round = (stalled
            && matches!(
                action,
                Action::DeclineAbility | Action::UseAbility(_) | Action::ExchangeDie { .. }
            ))
            || matches!(
                (&self.phase, action),
                (
                    Phase::Placement { .. },
                    Action::UseAbility(
                        AbilityUse::Anticipation { .. } | AbilityUse::Adaptation { .. }
                    )
                ) | (
                    Phase::Window {
                        window: Window::WorkingTogether {
                            resume: Resume::Placement { .. },
                            ..
                        },
                        ..
                    },
                    Action::ExchangeDie { .. }
                )
            );
        if may_end_round {
            return self.core.modules.radio_silence
                && self
                    .core
                    .route
                    .segments
                    .iter()
                    .skip(self.core.route.current)
                    .take(MAX_ADVANCE + 1)
                    .any(|s| s.has(RouteEvent::RadioSilence));
        }
        if !matches!(
            action,
            Action::PlaceDie { .. } | Action::Train { .. } | Action::PlaceTraffic { .. }
        ) {
            return false;
        }
        let core = &self.core;
        let weather = core.descent.step().is_some_and(|s| !s.weather.is_empty());
        let route = &core.route;
        let silence = core.modules.radio_silence
            && route
                .segments
                .iter()
                .skip(route.current)
                .take(MAX_ADVANCE + 1)
                .any(|s| s.has(RouteEvent::RadioSilence));
        weather || silence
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
        let add_extra = |mut seats: Vec<Seat>| {
            for seat in Seat::ALL {
                if !seats.contains(&seat) && self.can_use_extra(seat) {
                    seats.push(seat);
                }
            }
            seats
        };
        match &self.phase {
            Phase::Briefing { ready } => Status::Awaiting(waiting(ready)),
            Phase::Reroll { done, .. } => Status::Awaiting(add_extra(waiting(done))),
            Phase::Window {
                window: Window::Synchronisation { .. },
                waiting,
            } => Status::Awaiting(add_extra(waiting.clone())),
            Phase::Window { waiting, .. } => Status::Awaiting(waiting.clone()),
            Phase::Placement { active, .. } => Status::Awaiting(add_extra(vec![*active])),
            Phase::Stalled { passed, .. } => Status::Awaiting(
                Seat::ALL
                    .into_iter()
                    .filter(|seat| !passed.contains(seat) && self.can_use_extra(*seat))
                    .collect(),
            ),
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
            Action::DeclineAbility => self.decline_ability(seat, &mut fx)?,
            Action::PlaceDie { die, slot, focus } => {
                self.place(seat, Placement { die, slot, focus }, &mut fx)?
            }
            Action::PlaceTraffic { slot, focus } => {
                self.place_traffic(seat, slot, focus, &mut fx)?
            }
            Action::ExchangeDie { die } => self.exchange_die(seat, die, &mut fx)?,
            Action::UseAbility(using) => self.use_ability(seat, using, &mut fx)?,
            Action::Train { die, token_slot } => self.train(seat, (die, token_slot), &mut fx)?,
            Action::SpendRetry => self.spend_retry(seat, &mut fx)?,
            Action::SubmitReroll { dice } => self.reroll(seat, &dice, &mut fx)?,
        };
        if let Err(reason) = flow {
            self.finish(Outcome::Lost(reason), &mut fx);
        }
        Ok(fx.events)
    }

    fn view(&self, seat: Seat) -> CockpitView {
        CockpitView::new(self, seat)
    }

    /// The round timer starts immediately after rolling (Timer, rules §8.8).
    fn deadline(&self) -> Option<Duration> {
        let limit = self.core.modules.timer?;
        matches!(
            self.phase,
            Phase::Placement { .. }
                | Phase::Stalled { .. }
                | Phase::Reroll { .. }
                | Phase::Window { .. }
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
            // Starts the round (rolls) or reveals new dice.
            Action::Ready
            | Action::SubmitReroll { .. }
            | Action::UseAbility(AbilityUse::Anticipation { .. }) => Reversal::Never,
            Action::PlaceDie { slot, .. } if self.may_roll_synchronisation(*slot) => {
                Reversal::Never
            }
            _ if self.rolls(action) => Reversal::Never,
            // The partner saw it, so both pilots must agree.
            Action::PlaceDie { .. }
            | Action::DeclineAbility
            | Action::Train { .. }
            | Action::SpendRetry
            | Action::UseAbility(_)
            | Action::PlaceTraffic { .. }
            | Action::ExchangeDie { .. } => Reversal::WithConsent,
        }
    }
}
