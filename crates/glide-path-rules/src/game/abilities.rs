//! Using special abilities and the trainee token.

use crate::abilities::AbilityUse;
use crate::events::Event;
use crate::outcome::RuleError;
use crate::state::{Flow, Fx};
use crate::types::{DieId, Seat, SlotId};

use super::{GlidePath, Phase, Window};

impl GlidePath {
    /// Use a special ability (rules §7).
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
            AbilityUse::SteadyHands | AbilityUse::FeatheredThrottle
                if core.abilities.can_arm(
                    ability,
                    seat,
                    &core.panel,
                    &core.descent,
                    &core.modules,
                ) =>
            {
                core.abilities.armed.push(ability);
            }
            AbilityUse::SecondLook { die } => {
                let value = fx.roll();
                let target = core.die_mut(seat, die)?;
                target.value = value;
                let rerolled = vec![*target];
                fx.rerolled(seat, rerolled);
            }
            AbilityUse::MirrorImage { die } => {
                let target = core.die_mut(seat, die)?;
                *target = target.flipped();
                let turned = *target;
                fx.private(seat, Event::DieTurned { seat, die: turned });
            }
            _ => return Err(RuleError::NotNow),
        }
        core.abilities.spend(ability, seat);
        fx.emit(Event::AbilityUsed { seat, ability });
        Ok(Ok(()))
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
