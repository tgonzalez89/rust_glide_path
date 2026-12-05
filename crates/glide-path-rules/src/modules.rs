//! Module state (rules §8). Every module's state is public: both pilots see it, and the view
//! uses it to offer legal placements.
//!
//! The effects live with the round flow ([`crate::state::Core`]); this file holds each
//! module's state, its panel changes and its placement rules.

use std::fmt;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::data::ModuleTag;
use crate::outcome::RuleError;
use crate::panel::{Panel, Slot};
use crate::tuning::Tuning;
use crate::types::{Seat, SeatRule, SlotId, StationKind, ValueSet};

/// The active modules and their state.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent scenario modules can be combined"
)]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Modules {
    /// Fuel or Fuel Leak.
    pub fuel: Option<Fuel>,
    /// Trainee.
    pub trainee: Option<Trainee>,
    /// Wind.
    pub wind: Option<Wind>,
    /// Icy Runway.
    pub icy: Option<Icy>,
    /// System Faults.
    pub faults: Option<Faults>,
    /// Radio Silence: a marked route space skips the following briefing.
    pub radio_silence: bool,
    /// Timer: placement time per round.
    pub timer: Option<Duration>,
    /// Engine Out: Thrust is blocked, each pilot leaves one die unused, the plane advances.
    pub engine_out: bool,
    /// Stuck Gear: the gear is blocked.
    pub stuck_gear: bool,
    /// Late Clearance: the game starts below the first step.
    pub late_clearance: bool,
}

/// The fuel gauge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fuel {
    /// Fuel left; 0 is safe and -1 represents the X space.
    pub level: i16,
    /// Fuel Leak: the Fuel slot is blocked and uneven Thrust burns fuel instead.
    pub leak: bool,
    /// A die went on the Fuel slot this round.
    pub fed: bool,
}

impl Fuel {
    /// The displayed track position, including X after running out.
    #[must_use]
    pub fn level_label(&self) -> String {
        if self.level < 0 {
            "X".to_owned()
        } else {
            self.level.to_string()
        }
    }
}

/// The Trainee board.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trainee {
    /// Token values left in the row: the Captain's end first, the First Officer's last.
    pub row: Vec<u8>,
    /// Number of tokens taken from the Captain's end.
    #[serde(default)]
    pub taken_left: usize,
}

impl Trainee {
    pub(crate) const TOKEN_VALUES: [u8; 6] = [1, 2, 3, 4, 5, 6];

    /// The token nearest `seat`'s end of the row.
    #[must_use]
    pub fn next_for(&self, seat: Seat) -> Option<u8> {
        match seat {
            Seat::Captain => self.row.first().copied(),
            Seat::FirstOfficer => self.row.last().copied(),
        }
    }

    /// Take the token nearest `seat`'s end.
    pub(crate) fn take(&mut self, seat: Seat) -> Option<u8> {
        match seat {
            Seat::Captain if !self.row.is_empty() => {
                self.taken_left += 1;
                Some(self.row.remove(0))
            }
            Seat::Captain => None,
            Seat::FirstOfficer => self.row.pop(),
        }
    }

    /// The Training slot of `seat`.
    #[must_use]
    pub const fn slot(seat: Seat) -> SlotId {
        SlotId::new(
            StationKind::Training,
            match seat {
                Seat::Captain => 0,
                Seat::FirstOfficer => 1,
            },
        )
    }
}

/// The Wind ring.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wind {
    /// The dial's position.
    pub position: usize,
    /// Whether the ring is reversed.
    pub reverse: bool,
    /// The speed modifier at each position.
    pub values: Vec<i8>,
}

impl Wind {
    /// The speed modifier now.
    #[must_use]
    pub fn modifier(&self) -> i8 {
        self.values.get(self.position).copied().unwrap_or(0)
    }

    /// Turn the dial by `tilt` positions (wrapping).
    pub(crate) fn turn(&mut self, tilt: i8) {
        let len = i64::try_from(self.values.len()).unwrap_or(1).max(1);
        let position = i64::try_from(self.position).unwrap_or(0) + i64::from(tilt);
        self.position = usize::try_from(position.rem_euclid(len)).unwrap_or(0);
    }
}

/// The Icy Brake ladder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Icy {
    /// Rung values, in order.
    pub rungs: Vec<u8>,
    /// Rungs completed.
    pub completed: usize,
    /// The brake rating once every rung is completed.
    pub final_rating: u8,
}

impl Icy {
    /// Whether every rung is completed.
    #[must_use]
    pub fn done(&self) -> bool {
        self.completed >= self.rungs.len()
    }

    /// Complete `rung`; returns the new brake rating (the rung's value, or the final rating
    /// once every rung is done).
    pub fn complete(&mut self, rung: usize) -> u8 {
        self.completed = self.completed.max(rung + 1);
        if self.done() {
            self.final_rating
        } else {
            self.rungs.get(rung).copied().unwrap_or(0)
        }
    }
}

/// A fault token (rules §8.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum FaultId {
    /// Disables Focus; cleared by either pilot's 1.
    F1,
    /// Disables Brakes; cleared by an FO 2.
    F2,
    /// Disables Gear; cleared by an FO 3.
    F3,
    /// Disables Flaps; cleared by a CPT 4.
    F4,
    /// Disables the Captain's Comms; cleared by an FO 5.
    F5,
    /// Disables the First Officer's Comms; cleared by a CPT 6.
    F6,
}

impl FaultId {
    /// Every fault.
    pub const ALL: [Self; 6] = [Self::F1, Self::F2, Self::F3, Self::F4, Self::F5, Self::F6];

    /// The seat and value that clear it.
    #[must_use]
    pub const fn cleared_by(self) -> (SeatRule, u8) {
        match self {
            Self::F1 => (SeatRule::Either, 1),
            Self::F2 => (SeatRule::Only(Seat::FirstOfficer), 2),
            Self::F3 => (SeatRule::Only(Seat::FirstOfficer), 3),
            Self::F4 => (SeatRule::Only(Seat::Captain), 4),
            Self::F5 => (SeatRule::Only(Seat::FirstOfficer), 5),
            Self::F6 => (SeatRule::Only(Seat::Captain), 6),
        }
    }

    /// Whether it disables `slot`.
    #[must_use]
    pub const fn disables(self, slot: SlotId) -> bool {
        match (self, slot.station) {
            (Self::F1, StationKind::Focus)
            | (Self::F2, StationKind::Brakes | StationKind::IcyRung)
            | (Self::F3, StationKind::Gear)
            | (Self::F4, StationKind::Flaps) => true,
            (Self::F5, StationKind::Comms) => slot.index == 0,
            (Self::F6, StationKind::Comms) => slot.index > 0,
            _ => false,
        }
    }

    /// The token's short name ("F1" ... "F6").
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::F1 => "F1",
            Self::F2 => "F2",
            Self::F3 => "F3",
            Self::F4 => "F4",
            Self::F5 => "F5",
            Self::F6 => "F6",
        }
    }

    /// Its index: fixed, as saved games and slot ids refer to it.
    const fn index(self) -> u8 {
        match self {
            Self::F1 => 0,
            Self::F2 => 1,
            Self::F3 => 2,
            Self::F4 => 3,
            Self::F5 => 4,
            Self::F6 => 5,
        }
    }

    /// The slot that holds this token while it is active.
    #[must_use]
    pub const fn slot(self) -> SlotId {
        SlotId::new(StationKind::Fault, self.index())
    }

    /// The fault whose token is `slot`.
    #[must_use]
    pub fn of_slot(slot: SlotId) -> Option<Self> {
        if slot.station != StationKind::Fault {
            return None;
        }
        Self::ALL.into_iter().find(|f| f.index() == slot.index)
    }

    /// What it puts out of action.
    #[must_use]
    pub const fn target(self) -> &'static str {
        match self {
            Self::F1 => "Focus",
            Self::F2 => "Brakes",
            Self::F3 => "Gear",
            Self::F4 => "Flaps",
            Self::F5 => "CPT Comms",
            Self::F6 => "FO Comms",
        }
    }
}

impl fmt::Display for FaultId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (seat, value) = self.cleared_by();
        let seat = match seat {
            SeatRule::Only(Seat::Captain) => "CPT",
            SeatRule::Only(Seat::FirstOfficer) => "FO",
            SeatRule::Either => "either pilot",
        };
        write!(
            f,
            "{} ({} out; {seat} {value} clears it)",
            self.name(),
            self.target()
        )
    }
}

/// The fault tokens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Faults {
    /// Still face down.
    pub hidden: Vec<FaultId>,
    /// Revealed and not cleared.
    pub active: Vec<FaultId>,
}

impl Faults {
    /// Whether an active fault disables `slot`.
    #[must_use]
    pub fn disables(&self, slot: SlotId) -> bool {
        self.active.iter().any(|f| f.disables(slot))
    }
}

/// Where a placed value comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    /// A die from the hand.
    Die,
    /// A trainee token.
    Token,
}

impl Modules {
    /// The modules of these tags, at setup (the trainee row in order; shuffle it after).
    /// The wind's speed modifier now (0 without wind).
    #[must_use]
    pub fn wind_modifier(&self) -> i8 {
        self.wind.as_ref().map_or(0, Wind::modifier)
    }

    pub(crate) fn new(tags: &[ModuleTag], tuning: &Tuning, wind_reverse: bool) -> Self {
        let has = |tag| tags.contains(&tag);
        Self {
            fuel: (has(ModuleTag::Fuel) || has(ModuleTag::FuelLeak)).then(|| Fuel {
                level: tuning.fuel,
                leak: has(ModuleTag::FuelLeak),
                fed: false,
            }),
            trainee: has(ModuleTag::Trainee).then(|| Trainee {
                row: Trainee::TOKEN_VALUES.to_vec(),
                taken_left: 0,
            }),
            wind: has(ModuleTag::Wind).then(|| Wind {
                position: 0,
                reverse: wind_reverse,
                values: tuning
                    .wind_values
                    .iter()
                    .map(|value| if wind_reverse { -*value } else { *value })
                    .collect(),
            }),
            icy: has(ModuleTag::IcyRunway).then(|| Icy {
                rungs: tuning.icy_rungs.clone(),
                completed: 0,
                final_rating: tuning.icy_final,
            }),
            faults: has(ModuleTag::SystemFaults).then(|| Faults {
                hidden: FaultId::ALL
                    .into_iter()
                    .filter(|fault| {
                        !has(ModuleTag::StuckGear) || fault.cleared_by().0.allows(Seat::Captain)
                    })
                    .collect(),
                active: Vec::new(),
            }),
            radio_silence: has(ModuleTag::RadioSilence),
            timer: has(ModuleTag::Timer).then(|| Duration::from_secs(tuning.round_seconds)),
            engine_out: has(ModuleTag::EngineOut),
            stuck_gear: has(ModuleTag::StuckGear),
            late_clearance: has(ModuleTag::LateClearance),
        }
    }

    /// Change the base panel for these modules.
    pub(crate) fn adapt(&self, panel: &mut Panel) {
        let cpt = SeatRule::Only(Seat::Captain);
        let fo = SeatRule::Only(Seat::FirstOfficer);
        if let Some(fuel) = &self.fuel {
            let mut slot = Slot::new(StationKind::Fuel, 0, SeatRule::Either, ValueSet::ANY);
            slot.blocked = fuel.leak;
            panel.slots.push(slot);
        }
        if self.trainee.is_some() {
            panel
                .slots
                .push(Slot::new(StationKind::Training, 0, cpt, ValueSet::ANY));
            panel
                .slots
                .push(Slot::new(StationKind::Training, 1, fo, ValueSet::ANY));
        }
        if let Some(icy) = &self.icy {
            panel.slots.retain(|s| s.id.station != StationKind::Brakes);
            let mut index = 0;
            for (rung, value) in (0..).zip(&icy.rungs) {
                for seat in [cpt, SeatRule::Either] {
                    let mut slot =
                        Slot::new(StationKind::IcyRung, index, seat, ValueSet::of(&[*value]));
                    // Rungs go in order: a rung needs the one before completed.
                    slot.after =
                        (rung > 0).then(|| SlotId::new(StationKind::IcyRung, 2 * rung - 2));
                    slot.once = true;
                    panel.slots.push(slot);
                    index += 1;
                }
            }
        }
        for slot in &mut panel.slots {
            let station = slot.id.station;
            if (self.stuck_gear && station == StationKind::Gear)
                || (self.engine_out && station == StationKind::Thrust)
            {
                slot.blocked = true;
            }
        }
    }

    /// The module rules for putting `value` from `source` on `slot` (the panel's own rules are
    /// checked separately).
    pub(crate) fn check(
        &self,
        seat: Seat,
        value: u8,
        slot: SlotId,
        source: Source,
    ) -> Result<(), RuleError> {
        match (slot.station, source) {
            (StationKind::Training | StationKind::Focus, Source::Token) => {
                Err(RuleError::TokenNotAllowed(slot))
            }
            (StationKind::Training, Source::Die) => {
                let next = self.trainee.as_ref().and_then(|t| t.next_for(seat));
                match next {
                    Some(token) if token != value => Ok(()),
                    _ => Err(RuleError::CannotTrain),
                }
            }
            _ => Ok(()),
        }
    }

    /// Whether an active fault disables `slot`.
    #[must_use]
    pub fn disabled(&self, slot: SlotId) -> bool {
        self.faults.as_ref().is_some_and(|f| f.disables(slot))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wind_dial_wraps() {
        let mut wind = Wind {
            position: 0,
            reverse: false,
            values: Tuning::default().wind_values,
        };
        wind.turn(-1);
        assert_eq!((wind.position, wind.modifier()), (19, 3));
        wind.turn(2);
        assert_eq!((wind.position, wind.modifier()), (1, 3));
        wind.turn(2);
        assert_eq!(wind.modifier(), 2);
    }

    #[test]
    fn trainee_tokens_come_from_each_end() {
        let mut trainee = Trainee {
            row: vec![4, 1, 6],
            taken_left: 0,
        };
        assert_eq!(trainee.next_for(Seat::Captain), Some(4));
        assert_eq!(trainee.next_for(Seat::FirstOfficer), Some(6));
        assert_eq!(trainee.take(Seat::FirstOfficer), Some(6));
        assert_eq!(trainee.take(Seat::Captain), Some(4));
        assert_eq!(trainee.row, vec![1]);
    }

    #[test]
    fn faults_disable_their_station() {
        let comms = |index| SlotId::new(StationKind::Comms, index);
        assert!(FaultId::F5.disables(comms(0)) && !FaultId::F5.disables(comms(1)));
        assert!(FaultId::F6.disables(comms(2)) && !FaultId::F6.disables(comms(0)));
        assert!(FaultId::F2.disables(SlotId::new(StationKind::IcyRung, 3)));
        assert_eq!(FaultId::of_slot(FaultId::F4.slot()), Some(FaultId::F4));
    }

    #[test]
    fn modules_change_the_panel() {
        let tags = [
            ModuleTag::FuelLeak,
            ModuleTag::IcyRunway,
            ModuleTag::StuckGear,
            ModuleTag::Trainee,
        ];
        let modules = Modules::new(&tags, &Tuning::default(), false);
        let mut panel = Panel::base();
        modules.adapt(&mut panel);
        assert_eq!(panel.station(StationKind::Brakes).count(), 0);
        assert_eq!(panel.station(StationKind::IcyRung).count(), 8);
        assert_eq!(panel.station(StationKind::Training).count(), 2);
        assert!(panel.station(StationKind::Gear).all(|s| s.blocked));
        assert!(panel.station(StationKind::Fuel).all(|s| s.blocked));
        assert!(panel.all_deployed(StationKind::Gear));
    }
}
