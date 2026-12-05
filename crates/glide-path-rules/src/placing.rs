//! Where a die may go: the one placement check, used by the engine to accept a placement and by
//! the views to offer them.

use std::ops::RangeInclusive;

use crate::modules::{Modules, Source, Trainee};
use crate::outcome::RuleError;
use crate::panel::{Panel, focused};
use crate::types::{Die, DieId, Seat, SeatRule, SlotId, StationKind};

/// The Focus adjustments `tokens` Focus tokens allow, from `-tokens` to `+tokens`.
pub(crate) fn focus_range(tokens: u8) -> RangeInclusive<i8> {
    let tokens = i8::try_from(tokens).unwrap_or(i8::MAX);
    -tokens..=tokens
}

/// Whether a die's value still matters once it fits a slot of `station`: on the controls,
/// Comms (how far it reaches) and Fuel (how much it burns). Elsewhere only the cheapest Focus
/// that makes a die fit is allowed.
const fn value_counts(station: StationKind) -> bool {
    matches!(
        station,
        StationKind::Attitude | StationKind::Thrust | StationKind::Comms | StationKind::Fuel
    )
}

/// What decides whether a placement is legal.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Placing<'a> {
    pub(crate) panel: &'a Panel,
    pub(crate) modules: &'a Modules,
    /// Focus tokens the crew holds.
    pub(crate) focus: u8,
}

impl Placing<'_> {
    /// Validate the extra Traffic die, ignoring slot colour but not other restrictions.
    pub(crate) fn traffic_value(
        &self,
        value: u8,
        slot: SlotId,
        focus: i8,
    ) -> Result<(Seat, u8), RuleError> {
        if !matches!(
            slot.station,
            StationKind::Attitude
                | StationKind::Thrust
                | StationKind::Comms
                | StationKind::Gear
                | StationKind::Flaps
                | StationKind::Brakes
                | StationKind::Focus
        ) {
            return Err(RuleError::NotNow);
        }
        let target = self.panel.slot(slot).ok_or(RuleError::NoSuchSlot(slot))?;
        let owner = match target.seat {
            SeatRule::Only(seat) => seat,
            SeatRule::Either => Seat::FirstOfficer,
        };
        let die = Die {
            id: DieId(0),
            value,
        };
        Ok((owner, self.value(owner, die, slot, focus)?))
    }

    pub(crate) fn traffic_focus_choices(&self, value: u8, slot: SlotId) -> Vec<i8> {
        focus_range(self.focus)
            .filter(|focus| self.traffic_value(value, slot, *focus).is_ok())
            .collect()
    }
    /// Whether `seat` may put `value` from `source` on `slot`.
    pub(crate) fn fits(
        &self,
        seat: Seat,
        value: u8,
        slot: SlotId,
        source: Source,
    ) -> Result<(), RuleError> {
        self.panel.check(seat, value, slot)?;
        if self.modules.disabled(slot) {
            return Err(RuleError::Blocked(slot));
        }
        self.modules.check(seat, value, slot, source)
    }

    /// The value `seat`'s `die` would have on `slot` after `focus`, if the placement is legal.
    pub(crate) fn value(
        &self,
        seat: Seat,
        die: Die,
        slot: SlotId,
        focus: i8,
    ) -> Result<u8, RuleError> {
        if slot.station == StationKind::Training {
            return Err(RuleError::TrainingNeedsToken);
        }
        let value = focused(die.value, focus, self.focus)?;
        self.fits(seat, value, slot, Source::Die)?;
        if !value_counts(slot.station) {
            let cheaper = |f: i8| {
                focused(die.value, f, self.focus)
                    .is_ok_and(|v| self.fits(seat, v, slot, Source::Die).is_ok())
            };
            let size = focus.unsigned_abs();
            if focus_range(self.focus).any(|f| f.unsigned_abs() < size && cheaper(f)) {
                return Err(RuleError::NeedlessFocus);
            }
        }
        Ok(value)
    }

    /// The Focus adjustments that make `die` legal on `slot`, smallest first.
    pub(crate) fn focus_choices(&self, seat: Seat, die: Die, slot: SlotId) -> Vec<i8> {
        focus_range(self.focus)
            .filter(|focus| self.value(seat, die, slot, *focus).is_ok())
            .collect()
    }

    /// The die value and the token, if `seat` may put `die` on their Training slot and the
    /// next trainee token on `token_slot` (Trainee).
    pub(crate) fn train(
        &self,
        seat: Seat,
        die: Die,
        token_slot: SlotId,
    ) -> Result<(u8, u8), RuleError> {
        self.fits(seat, die.value, Trainee::slot(seat), Source::Die)?;
        let token = self
            .modules
            .trainee
            .as_ref()
            .and_then(|t| t.next_for(seat))
            .ok_or(RuleError::CannotTrain)?;
        self.fits(seat, token, token_slot, Source::Token)?;
        Ok((die.value, token))
    }

    /// Where the next trainee token could go if `die` goes on the Training slot (none if it
    /// cannot train).
    pub(crate) fn token_slots(&self, seat: Seat, die: Die) -> Vec<SlotId> {
        self.panel
            .slots
            .iter()
            .map(|s| s.id)
            .filter(|slot| self.train(seat, die, *slot).is_ok())
            .collect()
    }

    /// Whether `die` can go on `slot`: with some Focus, or (the Training slot) by training.
    pub(crate) fn fits_somehow(&self, seat: Seat, die: Die, slot: SlotId) -> bool {
        if slot.station == StationKind::Training {
            slot == Trainee::slot(seat) && !self.token_slots(seat, die).is_empty()
        } else {
            focus_range(self.focus).any(|focus| self.value(seat, die, slot, focus).is_ok())
        }
    }

    /// The slots `die` can go on, the Training slot last.
    pub(crate) fn targets(&self, seat: Seat, die: Die) -> Vec<SlotId> {
        let (training, mut slots): (Vec<SlotId>, Vec<SlotId>) = self
            .panel
            .slots
            .iter()
            .map(|s| s.id)
            .filter(|slot| self.fits_somehow(seat, die, *slot))
            .partition(|slot| slot.station == StationKind::Training);
        slots.extend(training);
        slots
    }

    /// Whether any die of `hand` can go on a slot `wanted` accepts.
    pub(crate) fn any_fits(
        &self,
        seat: Seat,
        hand: &[Die],
        wanted: impl Fn(SlotId) -> bool,
    ) -> bool {
        hand.iter().any(|die| {
            self.panel
                .slots
                .iter()
                .map(|s| s.id)
                .filter(|slot| wanted(*slot))
                .any(|slot| self.fits_somehow(seat, *die, slot))
        })
    }
}
