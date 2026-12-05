//! The cockpit panel: slots, their restrictions and the placement check.

use serde::{Deserialize, Serialize};

use crate::outcome::RuleError;
use crate::types::{MAX_FACE, MIN_FACE, Seat, SeatRule, SlotId, StationKind, ValueSet};

/// A die or trainee token placed on a slot this round.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placed {
    /// Whose die.
    pub seat: Seat,
    /// Its value (after Focus).
    pub value: u8,
    /// Whether this piece is a trainee token rather than a die.
    #[serde(default)]
    pub trainee_token: bool,
    /// Whether this is the extra Traffic die.
    #[serde(default)]
    pub traffic_die: bool,
    /// Whether it counts for a station's effect.
    pub live: bool,
}

impl Placed {
    /// A die that counts.
    #[must_use]
    pub const fn new(seat: Seat, value: u8) -> Self {
        Self {
            seat,
            value,
            trainee_token: false,
            traffic_die: false,
            live: true,
        }
    }
}

/// One place on the panel that holds a die.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slot {
    /// Which slot.
    pub id: SlotId,
    /// Who may use it.
    pub seat: SeatRule,
    /// The values it takes.
    pub values: ValueSet,
    /// A slot whose light must be on before this one can be used (Flaps, Brakes and Icy
    /// Brakes go in order).
    pub after: Option<SlotId>,
    /// Once its light is on, the slot cannot be used again (a completed Icy Brake rung).
    pub once: bool,
    /// Unusable (a blocker marker).
    pub blocked: bool,
    /// The die on it this round.
    pub occupant: Option<Placed>,
    /// Its light is on (persists across rounds).
    pub deployed: bool,
}

impl Slot {
    pub(crate) fn new(station: StationKind, index: u8, seat: SeatRule, values: ValueSet) -> Self {
        let ordered = matches!(station, StationKind::Flaps | StationKind::Brakes);
        Self {
            id: SlotId::new(station, index),
            seat,
            values,
            after: (ordered && index > 0).then(|| SlotId::new(station, index - 1)),
            once: false,
            blocked: false,
            occupant: None,
            deployed: false,
        }
    }
}

/// The shared panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Panel {
    /// Every slot, grouped by station.
    pub slots: Vec<Slot>,
}

impl Panel {
    /// The base panel (rules §3.1).
    #[must_use]
    pub fn base() -> Self {
        use StationKind::{Attitude, Brakes, Comms, Flaps, Focus, Gear, Thrust};
        let cpt = SeatRule::Only(Seat::Captain);
        let fo = SeatRule::Only(Seat::FirstOfficer);
        let any = ValueSet::ANY;
        let of = ValueSet::of;
        Self {
            slots: vec![
                Slot::new(Attitude, 0, cpt, any),
                Slot::new(Attitude, 1, fo, any),
                Slot::new(Thrust, 0, cpt, any),
                Slot::new(Thrust, 1, fo, any),
                Slot::new(Comms, 0, cpt, any),
                Slot::new(Comms, 1, fo, any),
                Slot::new(Comms, 2, fo, any),
                Slot::new(Gear, 0, cpt, of(&[1, 2])),
                Slot::new(Gear, 1, cpt, of(&[3, 4])),
                Slot::new(Gear, 2, cpt, of(&[5, 6])),
                Slot::new(Flaps, 0, fo, of(&[1, 2])),
                Slot::new(Flaps, 1, fo, of(&[2, 3])),
                Slot::new(Flaps, 2, fo, of(&[3, 4])),
                Slot::new(Flaps, 3, fo, of(&[5, 6])),
                Slot::new(Brakes, 0, cpt, of(&[2])),
                Slot::new(Brakes, 1, cpt, of(&[4])),
                Slot::new(Brakes, 2, cpt, of(&[6])),
                Slot::new(Focus, 0, SeatRule::Either, any),
                Slot::new(Focus, 1, SeatRule::Either, any),
                Slot::new(Focus, 2, SeatRule::Either, any),
            ],
        }
    }

    /// The slot `id`.
    #[must_use]
    pub fn slot(&self, id: SlotId) -> Option<&Slot> {
        self.slots.iter().find(|s| s.id == id)
    }

    pub(crate) fn slot_mut(&mut self, id: SlotId) -> Option<&mut Slot> {
        self.slots.iter_mut().find(|s| s.id == id)
    }

    /// The slots of `station`, in order.
    pub fn station(&self, station: StationKind) -> impl Iterator<Item = &Slot> {
        self.slots.iter().filter(move |s| s.id.station == station)
    }

    /// Whether every unblocked slot of `station` is deployed.
    #[must_use]
    pub fn all_deployed(&self, station: StationKind) -> bool {
        self.station(station).all(|s| s.blocked || s.deployed)
    }

    /// The Captain's and First Officer's values on a two-slot station (Attitude, Thrust),
    /// once both are placed and count.
    #[must_use]
    pub fn pair(&self, station: StationKind) -> Option<(u8, u8)> {
        let value = |seat| {
            self.station(station)
                .filter_map(|s| s.occupant)
                .find(|p| p.seat == seat && p.live)
                .map(|p| p.value)
        };
        Some((value(Seat::Captain)?, value(Seat::FirstOfficer)?))
    }

    /// Whether every unblocked slot of `station` holds a die.
    #[must_use]
    pub fn filled(&self, station: StationKind) -> bool {
        self.station(station)
            .all(|s| s.blocked || s.occupant.is_some())
    }

    /// Whether `seat` may place a die showing `value` on slot `id` (rules §3).
    ///
    /// # Errors
    ///
    /// Returns why not.
    pub fn check(&self, seat: Seat, value: u8, id: SlotId) -> Result<(), RuleError> {
        let slot = self.slot(id).ok_or(RuleError::NoSuchSlot(id))?;
        if slot.blocked {
            return Err(RuleError::Blocked(id));
        }
        if slot.occupant.is_some() {
            return Err(RuleError::Occupied(id));
        }
        if slot.once && slot.deployed {
            return Err(RuleError::Completed(id));
        }
        if !slot.seat.allows(seat) {
            return Err(RuleError::NotYourSlot(id));
        }
        if !slot.values.contains(value) {
            return Err(RuleError::ValueNotAllowed { slot: id, value });
        }
        if let Some(before) = slot.after
            && !self.slot(before).is_some_and(|s| s.deployed)
        {
            return Err(RuleError::OutOfOrder(id));
        }
        Ok(())
    }

    /// Take every die off the panel (lights stay on); cleared fault tokens go away.
    pub(crate) fn clear(&mut self) {
        self.slots
            .retain(|s| !(s.id.station == StationKind::Fault && s.occupant.is_some()));
        for slot in &mut self.slots {
            slot.occupant = None;
        }
    }
}

/// The value of a die showing `value` after spending Focus to change it by `focus`, with
/// `tokens` Focus tokens available.
///
/// # Errors
///
/// Returns an error if there are not enough tokens or the result is not a die face.
pub fn focused(value: u8, focus: i8, tokens: u8) -> Result<u8, RuleError> {
    if focus.unsigned_abs() > tokens {
        return Err(RuleError::NotEnoughFocus);
    }
    let result = i16::from(value) + i16::from(focus);
    u8::try_from(result)
        .ok()
        .filter(|v| (MIN_FACE..=MAX_FACE).contains(v))
        .ok_or(RuleError::FocusOutOfRange)
}

#[cfg(test)]
mod tests {
    use super::*;
    use StationKind::{Attitude, Brakes, Comms, Flaps, Focus, Gear};

    const CPT: Seat = Seat::Captain;
    const FO: Seat = Seat::FirstOfficer;

    fn slot(station: StationKind, index: u8) -> SlotId {
        SlotId::new(station, index)
    }

    #[test]
    fn the_base_panel_matches_the_rules() {
        let panel = Panel::base();
        assert_eq!(panel.station(Comms).count(), 3);
        assert_eq!(panel.station(Flaps).count(), 4);
        assert_eq!(panel.slots.len(), 20);
    }

    #[test]
    fn seats_values_and_occupancy_are_checked() {
        let mut panel = Panel::base();
        assert_eq!(panel.check(CPT, 4, slot(Attitude, 0)), Ok(()));
        assert_eq!(
            panel.check(FO, 4, slot(Attitude, 0)),
            Err(RuleError::NotYourSlot(slot(Attitude, 0)))
        );
        assert_eq!(panel.check(CPT, 2, slot(Gear, 0)), Ok(()));
        assert_eq!(
            panel.check(CPT, 3, slot(Gear, 0)),
            Err(RuleError::ValueNotAllowed {
                slot: slot(Gear, 0),
                value: 3
            })
        );
        assert_eq!(panel.check(FO, 6, slot(Focus, 2)), Ok(()));
        assert_eq!(
            panel.check(CPT, 1, slot(Gear, 9)),
            Err(RuleError::NoSuchSlot(slot(Gear, 9)))
        );
        if let Some(slot) = panel.slot_mut(slot(Attitude, 0)) {
            slot.occupant = Some(Placed::new(CPT, 4));
        }
        assert_eq!(
            panel.check(CPT, 4, slot(Attitude, 0)),
            Err(RuleError::Occupied(slot(Attitude, 0)))
        );
        if let Some(slot) = panel.slot_mut(slot(Gear, 1)) {
            slot.blocked = true;
        }
        assert_eq!(
            panel.check(CPT, 3, slot(Gear, 1)),
            Err(RuleError::Blocked(slot(Gear, 1)))
        );
        panel.clear();
        assert_eq!(panel.check(CPT, 4, slot(Attitude, 0)), Ok(()));
    }

    #[test]
    fn flaps_and_brakes_go_in_order() {
        let mut panel = Panel::base();
        assert_eq!(
            panel.check(FO, 2, slot(Flaps, 1)),
            Err(RuleError::OutOfOrder(slot(Flaps, 1)))
        );
        assert_eq!(panel.check(FO, 2, slot(Flaps, 0)), Ok(()));
        if let Some(slot) = panel.slot_mut(slot(Flaps, 0)) {
            slot.deployed = true;
        }
        assert_eq!(panel.check(FO, 2, slot(Flaps, 1)), Ok(()));
        assert_eq!(
            panel.check(CPT, 4, slot(Brakes, 1)),
            Err(RuleError::OutOfOrder(slot(Brakes, 1)))
        );
        // Gear has no order.
        assert_eq!(panel.check(CPT, 5, slot(Gear, 2)), Ok(()));
    }

    #[test]
    fn focus_changes_values_within_the_die() {
        assert_eq!(focused(3, 2, 3), Ok(5));
        assert_eq!(focused(3, -2, 2), Ok(1));
        assert_eq!(focused(3, 0, 0), Ok(3));
        assert_eq!(focused(3, 2, 1), Err(RuleError::NotEnoughFocus));
        assert_eq!(focused(6, 1, 3), Err(RuleError::FocusOutOfRange));
        assert_eq!(focused(1, -1, 3), Err(RuleError::FocusOutOfRange));
    }

    #[test]
    fn pairs_and_fill_state() {
        let mut panel = Panel::base();
        assert_eq!(panel.pair(Attitude), None);
        for (index, seat, value) in [(0, CPT, 3), (1, FO, 5)] {
            if let Some(slot) = panel.slot_mut(slot(Attitude, index)) {
                slot.occupant = Some(Placed::new(seat, value));
            }
        }
        assert_eq!(panel.pair(Attitude), Some((3, 5)));
        if let Some(slot) = panel.slot_mut(slot(Attitude, 1)) {
            slot.occupant = Some(Placed {
                live: false,
                ..Placed::new(FO, 5)
            });
        }
        // A die that doesn't count fills the slot but makes no pair.
        assert_eq!(panel.pair(Attitude), None);
        assert!(panel.filled(Attitude));
        assert!(panel.filled(Attitude));
        assert!(!panel.filled(Comms));
        assert!(!panel.all_deployed(Gear));
    }
}
