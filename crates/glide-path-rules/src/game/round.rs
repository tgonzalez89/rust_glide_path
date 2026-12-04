//! The round: briefing, the roll, the end of the round and the landing.

use crate::abilities::AbilityId;
use crate::events::Event;
use crate::flight::{RouteEvent, Weather};
use crate::outcome::{LossReason, Outcome, RuleError, WinFailure};
use crate::state::{Flow, Fx};
use crate::types::{Die, DieId, Seat, StationKind};

use super::{GlidePath, Phase, Window};

impl GlidePath {
    /// The weather this round.
    pub(super) fn weather(&self, weather: Weather) -> bool {
        self.core
            .descent
            .step()
            .is_some_and(|s| s.weather.contains(&weather))
    }

    pub(super) fn ready(&mut self, seat: Seat, fx: &mut Fx<'_, '_>) -> Result<Flow, RuleError> {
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
    pub(super) fn start_round(&mut self, fx: &mut Fx<'_, '_>) {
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
    pub(super) fn after_roll(&mut self, first: Seat, fx: &Fx<'_, '_>) {
        if self.core.modules.engine_out && !self.weather(Weather::LowVisibility) {
            self.phase = Phase::SetAside {
                next: first,
                done: Vec::new(),
            };
        } else {
            self.start_placement(first, fx);
        }
    }

    pub(super) fn open(&mut self, window: Window, waiting: Vec<Seat>, fx: &mut Fx<'_, '_>) {
        fx.emit(Event::WindowOpened {
            ability: window.ability(),
            seats: waiting.clone(),
        });
        self.phase = Phase::Window { window, waiting };
    }

    /// Each pilot rolls their dice (rules §5.1, §8.10).
    pub(super) fn roll(&mut self, fx: &mut Fx<'_, '_>) {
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

    /// The end of a round (rules §5.3), or of the game after the final round (§5.4).
    pub(super) fn end_round(&mut self, fx: &mut Fx<'_, '_>) -> Flow {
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
    pub(super) fn land(&mut self, fx: &mut Fx<'_, '_>) {
        let failures = self.landing_failures();
        let outcome = if failures.is_empty() {
            Outcome::Landed
        } else {
            Outcome::RoughLanding(failures)
        };
        self.finish(outcome, fx);
    }

    /// The landing conditions W1–W5 that fail.
    pub(super) fn landing_failures(&self) -> Vec<WinFailure> {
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

    pub(super) fn finish(&mut self, outcome: Outcome, fx: &mut Fx<'_, '_>) {
        fx.emit(Event::GameOver(outcome.clone()));
        self.phase = Phase::Finished(outcome);
    }
}
