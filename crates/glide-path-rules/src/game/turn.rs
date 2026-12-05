//! Turns: placing, passing, retries and rerolls.

use crate::abilities::AbilityId;
use crate::events::Event;
use crate::flight::Weather;
use crate::outcome::RuleError;
use crate::state::{Flow, Fx, Placement};
use crate::types::{Die, DieId, Seat, SlotId, StationKind};

use super::{GlidePath, Phase, Window};

impl GlidePath {
    pub(super) fn start_placement(&mut self, active: Seat, _fx: &Fx<'_, '_>) {
        self.phase = Phase::Placement {
            active,
            retried: false,
        };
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
        self.active(seat)?;
        if let Err(loss) = self.core.place(seat, placement, fx)? {
            return Ok(Err(loss));
        }
        self.after_placement(seat, fx);
        Ok(self.after_turn(seat, slot, fx))
    }

    pub(super) fn after_turn(&mut self, seat: Seat, _slot: SlotId, fx: &mut Fx<'_, '_>) -> Flow {
        if self.synchronisation_ready() {
            self.core
                .abilities
                .spend(AbilityId::Synchronisation, Seat::FirstOfficer);
            let value = super::round::traffic_face(fx.roll());
            fx.emit(Event::SynchronisationRolled { value });
            let possible = self.core.panel.slots.iter().any(|slot| {
                !self
                    .core
                    .placing()
                    .traffic_focus_choices(value, slot.id)
                    .is_empty()
            });
            if possible {
                self.open(
                    Window::Synchronisation { by: seat, value },
                    vec![Seat::FirstOfficer],
                    fx,
                );
                return Ok(());
            }
            fx.emit(Event::SynchronisationDiscarded);
        }
        self.next_turn(seat, fx)
    }

    fn synchronisation_ready(&self) -> bool {
        self.core
            .abilities
            .available(AbilityId::Synchronisation, Seat::FirstOfficer)
            && [StationKind::Gear, StationKind::Flaps]
                .iter()
                .all(|station| {
                    self.core
                        .panel
                        .station(*station)
                        .any(|slot| slot.occupant.is_some_and(|p| !p.trainee_token))
                })
    }

    pub(super) fn may_roll_synchronisation(&self, slot: SlotId) -> bool {
        let other = match slot.station {
            StationKind::Gear => StationKind::Flaps,
            StationKind::Flaps => StationKind::Gear,
            _ => return false,
        };
        self.core
            .abilities
            .available(AbilityId::Synchronisation, Seat::FirstOfficer)
            && self
                .core
                .panel
                .station(other)
                .any(|s| s.occupant.is_some_and(|p| !p.trainee_token))
    }

    pub(super) fn place_traffic(
        &mut self,
        seat: Seat,
        slot: SlotId,
        focus: i8,
        fx: &mut Fx<'_, '_>,
    ) -> Result<Flow, RuleError> {
        let Phase::Window {
            window: Window::Synchronisation { by, value },
            ref waiting,
        } = self.phase
        else {
            return Err(RuleError::NotNow);
        };
        if seat != Seat::FirstOfficer || !waiting.contains(&seat) {
            return Err(RuleError::NotNow);
        }
        if let Err(loss) = self.core.place_traffic(value, slot, focus, fx)? {
            return Ok(Err(loss));
        }
        Ok(self.next_turn(by, fx))
    }

    /// Weather after a placement (rules §8.10): Turbulence rerolls the pilot's other dice;
    /// Low Visibility brings a reserve die (and with Turbulence too, rerolls the hand).
    pub(super) fn after_placement(&mut self, seat: Seat, fx: &mut Fx<'_, '_>) {
        let turbulence = self.weather(Weather::Turbulence);
        let low_visibility = self.weather(Weather::LowVisibility);
        let core = &mut self.core;
        let mut rolled = Vec::new();
        if low_visibility && *core.reserve.get(seat) > 0 {
            let reserve = core.reserve.get_mut(seat);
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

    /// The partner's turn if they can place a die, else the same pilot's, else handle a stall.
    pub(super) fn next_turn(&mut self, seat: Seat, fx: &mut Fx<'_, '_>) -> Flow {
        self.give_turn([seat.partner(), seat], false, fx)
    }

    /// The turn to the first of `order` who can place a die (`retried`: the first has spent a
    /// Retry this turn). If neither can, offer eligible abilities before ending the round.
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
        if Seat::ALL.iter().any(|s| self.core.placements_left(*s) > 0)
            && Seat::ALL.iter().any(|s| self.can_use_extra(*s))
        {
            self.phase = Phase::Stalled {
                order,
                retried,
                passed: Vec::new(),
            };
            return Ok(());
        }
        self.finish_no_placement(fx)
    }

    fn finish_no_placement(&mut self, fx: &mut Fx<'_, '_>) -> Flow {
        if Seat::ALL
            .iter()
            .any(|s| !self.core.hands.get(*s).is_empty())
        {
            fx.emit(Event::NoPlacement);
            self.core.hands = crate::types::SeatMap::default();
        }
        self.end_round(fx)
    }

    pub(super) fn decline_ability(
        &mut self,
        seat: Seat,
        fx: &mut Fx<'_, '_>,
    ) -> Result<Flow, RuleError> {
        if !self.can_use_extra(seat) {
            return Err(RuleError::NotNow);
        }
        let Phase::Stalled { passed, .. } = &mut self.phase else {
            return Err(RuleError::NotNow);
        };
        if passed.contains(&seat) {
            return Err(RuleError::AlreadyDone);
        }
        passed.push(seat);
        let passed = passed.clone();
        if Seat::ALL
            .iter()
            .any(|s| !passed.contains(s) && self.can_use_extra(*s))
        {
            Ok(Ok(()))
        } else {
            Ok(self.finish_no_placement(fx))
        }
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
        self.core.retry_supply += 1;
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
