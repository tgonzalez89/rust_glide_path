//! Turns: placing, passing, setting aside, retries and rerolls.

use crate::abilities::AbilityId;
use crate::events::Event;
use crate::flight::Weather;
use crate::outcome::RuleError;
use crate::state::{Flow, Fx, Placement};
use crate::types::{Die, DieId, Seat, SlotId, StationKind};

use super::{GlidePath, Phase, Window};

impl GlidePath {
    pub(super) fn start_placement(&mut self, active: Seat, fx: &Fx<'_, '_>) {
        self.core.placement_started = fx.ctx.now;
        self.phase = Phase::Placement {
            active,
            retried: false,
        };
    }

    pub(super) fn set_aside(
        &mut self,
        seat: Seat,
        die: DieId,
        fx: &mut Fx<'_, '_>,
    ) -> Result<Flow, RuleError> {
        let Phase::SetAside { next, done } = &mut self.phase else {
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
        let first = *next;
        let all = done.len() == Seat::ALL.len();
        fx.emit(Event::SetAside { seat });
        if all {
            self.start_placement(first, fx);
        }
        Ok(Ok(()))
    }

    pub(super) fn active(&self, seat: Seat) -> Result<(), RuleError> {
        match self.phase {
            Phase::Placement { active, .. } if active == seat => Ok(()),
            _ => Err(RuleError::NotNow),
        }
    }

    pub(super) fn place(
        &mut self,
        seat: Seat,
        placement: Placement,
        fx: &mut Fx<'_, '_>,
    ) -> Result<Flow, RuleError> {
        let slot = placement.slot;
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
    pub(super) fn after_turn(&mut self, seat: Seat, slot: SlotId, fx: &mut Fx<'_, '_>) -> Flow {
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
    pub(super) fn pass(&mut self, seat: Seat, fx: &mut Fx<'_, '_>) -> Result<Flow, RuleError> {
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

    /// Weather after a placement (rules §8.10): Turbulence rerolls the pilot's other dice;
    /// Low Visibility brings a reserve die (and with Turbulence too, rerolls the hand).
    pub(super) fn after_placement(&mut self, seat: Seat, fx: &mut Fx<'_, '_>) {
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
        if !rolled.is_empty() {
            fx.rerolled(seat, rolled);
        }
    }

    /// The partner's turn if they can place a die, else the same pilot's, else the round ends.
    pub(super) fn next_turn(&mut self, seat: Seat, fx: &mut Fx<'_, '_>) -> Flow {
        self.give_turn([seat.partner(), seat], false, fx)
    }

    /// The turn to the first of `order` who can place a die (`retried`: the first has spent a
    /// Retry this turn). If neither can, leftover dice are ignored and the round ends.
    pub(super) fn give_turn(
        &mut self,
        order: [Seat; 2],
        retried: bool,
        fx: &mut Fx<'_, '_>,
    ) -> Flow {
        let [first, _] = order;
        if let Some(active) = order.into_iter().find(|s| self.core.can_place(*s)) {
            self.phase = Phase::Placement {
                active,
                retried: retried && active == first,
            };
            return Ok(());
        }
        if Seat::ALL
            .iter()
            .any(|s| !self.core.hands.get(*s).is_empty())
        {
            fx.emit(Event::NoPlacement);
            self.core.hands = crate::types::SeatMap::default();
        }
        self.end_round(fx)
    }

    pub(super) fn spend_retry(
        &mut self,
        seat: Seat,
        fx: &mut Fx<'_, '_>,
    ) -> Result<Flow, RuleError> {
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
            next: active,
            done: Vec::new(),
        };
        Ok(Ok(()))
    }

    pub(super) fn reroll(
        &mut self,
        seat: Seat,
        dice: &[DieId],
        fx: &mut Fx<'_, '_>,
    ) -> Result<Flow, RuleError> {
        let Phase::Reroll { next, done } = &mut self.phase else {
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
        let active = *next;
        let all = done.len() == Seat::ALL.len();
        fx.rerolled(seat, rerolled);
        if !all {
            return Ok(Ok(()));
        }
        Ok(self.give_turn([active, active.partner()], true, fx))
    }
}
