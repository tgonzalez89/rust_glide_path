//! Special ability actions and the trainee token.

use crate::abilities::AbilityUse;
use crate::events::Event;
use crate::outcome::RuleError;
use crate::state::{Flow, Fx};
use crate::types::{DieId, Seat, SlotId};

use super::{GlidePath, Phase, Resume, Window};

impl GlidePath {
    pub(super) fn use_ability(
        &mut self,
        seat: Seat,
        using: AbilityUse,
        fx: &mut Fx<'_, '_>,
    ) -> Result<Flow, RuleError> {
        let ability = using.ability();
        if !self.core.abilities.available(ability, seat) {
            return Err(RuleError::NotAvailable(ability));
        }
        let resume = match &self.phase {
            Phase::Placement { active, retried } => Resume::Placement {
                active: *active,
                retried: *retried,
            },
            Phase::Stalled {
                order,
                retried,
                passed,
            } if !passed.contains(&seat) => Resume::Stalled {
                order: *order,
                retried: *retried,
            },
            Phase::Reroll { next, done } => Resume::Reroll {
                next: *next,
                done: done.clone(),
            },
            Phase::Window {
                window: Window::Synchronisation { by, value },
                ..
            } => Resume::Synchronisation {
                by: *by,
                value: *value,
            },
            _ => return Err(RuleError::NotNow),
        };
        match using {
            AbilityUse::Anticipation { die } => {
                if self
                    .core
                    .descent
                    .step()
                    .is_none_or(|step| step.first != seat)
                    || self.core.hands.get(seat).len() + usize::from(*self.core.reserve.get(seat))
                        != usize::from(self.core.tuning.dice_per_seat)
                {
                    return Err(RuleError::NotNow);
                }
                self.core.die_mut(seat, die)?;
                let value = fx.roll();
                let target = self.core.die_mut(seat, die)?;
                target.value = value;
                fx.rerolled(seat, vec![*target]);
            }
            AbilityUse::Adaptation { die } => {
                let target = self.core.die_mut(seat, die)?;
                *target = target.flipped();
                fx.private(seat, Event::DieTurned { seat, die: *target });
            }
            AbilityUse::WorkingTogether { die } => {
                let value = self.core.die_mut(seat, die)?.value;
                if self.core.hands.get(seat.partner()).is_empty() {
                    return Err(RuleError::NotNow);
                }
                self.core.abilities.spend(ability, seat);
                fx.emit(Event::AbilityUsed { seat, ability });
                self.open(
                    Window::WorkingTogether {
                        by: seat,
                        die,
                        value,
                        resume,
                    },
                    vec![seat.partner()],
                    fx,
                );
                return Ok(Ok(()));
            }
        }
        self.core.abilities.spend(ability, seat);
        fx.emit(Event::AbilityUsed { seat, ability });
        match resume {
            Resume::Placement { active, retried } => {
                Ok(self.give_turn([active, active.partner()], retried, fx))
            }
            Resume::Stalled { order, retried } => Ok(self.give_turn(order, retried, fx)),
            _ => Ok(Ok(())),
        }
    }

    pub(super) fn exchange_die(
        &mut self,
        seat: Seat,
        die: DieId,
        fx: &mut Fx<'_, '_>,
    ) -> Result<Flow, RuleError> {
        let Phase::Window {
            window:
                Window::WorkingTogether {
                    by,
                    die: offered,
                    resume,
                    ..
                },
            waiting,
        } = &self.phase
        else {
            return Err(RuleError::NotNow);
        };
        if !waiting.contains(&seat) || seat != by.partner() {
            return Err(RuleError::NotNow);
        }
        let (by, offered, resume) = (*by, *offered, resume.clone());
        let incoming = self.core.die_mut(seat, die)?.value;
        let outgoing = self.core.die_mut(by, offered)?.value;
        self.core.die_mut(seat, die)?.value = outgoing;
        self.core.die_mut(by, offered)?.value = incoming;
        let first = *self.core.die_mut(by, offered)?;
        let second = *self.core.die_mut(seat, die)?;
        fx.private(
            by,
            Event::DieExchanged {
                seat: by,
                die: first,
            },
        );
        fx.private(seat, Event::DieExchanged { seat, die: second });
        match resume {
            Resume::Placement { active, retried } => {
                Ok(self.give_turn([active, active.partner()], retried, fx))
            }
            Resume::Stalled { order, retried } => Ok(self.give_turn(order, retried, fx)),
            _ => {
                self.phase = resume.restore();
                Ok(Ok(()))
            }
        }
    }

    pub(super) fn train(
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
}
