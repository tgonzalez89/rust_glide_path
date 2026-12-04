//! Art keys and anchor names: the link between the rules and what gets drawn.
//!
//! An [`ArtKey`] names one kind of drawing (a die face, a station plate, a weather badge). The
//! code-drawn look of every key is an exhaustive `match` in the Bevy front end, so a new rule
//! variant does not compile until it has one; hand-drawn art (the skin, `ui/skin.rs`) is keyed the same
//! way. An [`Anchor`] names a spot on a board where an element sits.
//!
//! Every [`ModuleTag`] and [`AbilityId`] has a key ([`ArtKey::Module`], [`ArtKey::Ability`]),
//! so a new module or ability needs a drawing before it compiles.

use glide_path_rules::{AbilityId, FaultId, ModuleTag, Seat, SlotId, StationKind, Weather};
use serde::Deserialize;

/// The boards the cockpit is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub(crate) enum Board {
    /// The stations and their slots.
    Panel,
    /// The approach route: segments, traffic, the plane, the runway.
    Route,
    /// The descent profile: altitude steps, weather, retry tokens.
    Descent,
    /// The pilot's unplaced dice.
    Hand,
    /// Tilt, speed, tokens and the numbers around them.
    Instruments,
    /// The module widgets, rule badges and ability cards.
    Modules,
}

/// Where a speed falls against the drag thresholds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub(crate) enum Zone {
    /// Below the low threshold: the plane does not advance.
    Slow,
    /// Between the thresholds: it advances one segment.
    Steady,
    /// Above the high threshold: it advances two.
    Fast,
}

/// A line of text on the instruments board.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub(crate) enum Note {
    /// The tilt and its limit.
    Tilt,
    /// The drag thresholds.
    Drag,
    /// The round and the altitude.
    Round,
    /// The brakes (and the final speed, once known).
    Brakes,
    /// Token supplies.
    Supply,
    /// The partner's dice and the reserves.
    Crew,
}

/// One kind of drawing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub(crate) enum ArtKey {
    // Plates and tiles: the static backgrounds.
    /// A board's background.
    Plate(Board),
    /// A route segment tile.
    RouteSegment,
    /// The route's last segment.
    Runway,
    /// A descent profile step tile.
    DescentStep,
    /// The descent profile's last step (the final round).
    Ground,
    /// A station's plate on the panel.
    Station(StationKind),
    /// An empty slot, coloured by who may use it (`None`: either pilot).
    Slot(Option<Seat>),
    // Pieces: what moves or changes.
    /// A pilot's die showing a value.
    Die(Seat, u8),
    /// The plane on the route.
    Plane,
    /// Traffic tokens on a segment.
    Traffic,
    /// A traffic die printed on a segment (rolled when the plane arrives).
    TrafficDie,
    /// A heading limit printed on a segment.
    Heading,
    /// A retry token.
    Retry,
    /// A blocker marker on a slot.
    Blocker,
    /// A slot's light, on or off.
    Light(bool),
    /// A weather badge on a descent step.
    Weather(Weather),
    /// Who places first in a round.
    First(Seat),
    /// The tilt dial's face.
    TiltDial,
    /// The tilt dial's horizon bar (turned by the tilt).
    Needle,
    /// One speed on the speed scale.
    SpeedCell(Zone),
    /// A focus token.
    Focus,
    /// A line of text.
    Readout,
    // The modules board.
    /// A module widget's plate, titled.
    Module(ModuleTag),
    /// A module without state, as a small badge.
    Badge(ModuleTag),
    /// One unit of the fuel gauge.
    FuelCell,
    /// A trainee token with its value.
    TraineeToken,
    /// A position of the wind dial.
    WindCell,
    /// A rung of the icy ladder, completed or not.
    Rung(bool),
    /// A fault token: revealed (`Some`) or face down.
    Fault(Option<FaultId>),
    /// An ability card.
    Ability(AbilityId),
}

/// A named spot on a board.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub(crate) enum Anchor {
    /// The whole board.
    Board,
    /// A route segment (from the start; the last is the runway).
    Segment(usize),
    /// Where a segment's traffic shows.
    SegmentTraffic(usize),
    /// Where a segment's printed traffic dice show.
    SegmentDice(usize),
    /// Where a segment's heading limit shows.
    SegmentHeading(usize),
    /// Where the plane sits on a segment.
    PlaneSpot(usize),
    /// A descent step (from the top; the last is the ground).
    Step(usize),
    /// Who places first on a step.
    StepFirst(usize),
    /// A step's retry token.
    StepRetry(usize),
    /// A step's weather badge number `k`.
    StepWeather(usize, usize),
    /// A station's plate.
    Station(StationKind),
    /// A slot.
    Slot(SlotId),
    /// A slot's light.
    SlotLight(SlotId),
    /// Die number `n` in the hand.
    HandDie(usize),
    /// The tilt dial.
    TiltDial,
    /// The tilt dial's horizon bar.
    TiltNeedle,
    /// Speed `n` on the speed scale.
    SpeedCell(u8),
    /// Focus token spot `n`.
    FocusToken(usize),
    /// Retry token spot `n`.
    RetryToken(usize),
    /// A line of text.
    Note(Note),
    /// A module widget's plate.
    Module(ModuleTag),
    /// The text beside a module widget's title.
    ModuleReadout(ModuleTag),
    /// Cell `n` of a module widget.
    ModuleCell(ModuleTag, usize),
    /// Badge `n`.
    Badge(usize),
    /// Ability card `n`.
    Card(usize),
}

/// A module's name, short, for titles, badges and scenario cards.
pub(crate) const fn module_name(tag: ModuleTag) -> &'static str {
    match tag {
        ModuleTag::Fuel => "Fuel",
        ModuleTag::FuelLeak => "Fuel leak",
        ModuleTag::Trainee => "Trainee",
        ModuleTag::Crosswind => "Crosswind",
        ModuleTag::Headwind => "Headwind",
        ModuleTag::IcyRunway => "Icy runway",
        ModuleTag::SystemFaults => "System faults",
        ModuleTag::Timer => "Timer",
        ModuleTag::StuckGear => "Stuck gear",
        ModuleTag::EngineOut => "Engines out",
        ModuleTag::LateClearance => "Late clearance",
    }
}

/// Every module.
#[cfg(test)]
pub(crate) const MODULES: [ModuleTag; 11] = [
    ModuleTag::Fuel,
    ModuleTag::FuelLeak,
    ModuleTag::Trainee,
    ModuleTag::Crosswind,
    ModuleTag::Headwind,
    ModuleTag::IcyRunway,
    ModuleTag::SystemFaults,
    ModuleTag::Timer,
    ModuleTag::StuckGear,
    ModuleTag::EngineOut,
    ModuleTag::LateClearance,
];

#[cfg(test)]
impl ArtKey {
    /// Every key, for the coverage report (a test checks that every key a scene uses is here).
    pub(crate) fn all() -> Vec<Self> {
        use crate::ui::layout::STATIONS;
        let mut keys = vec![
            Self::RouteSegment,
            Self::Runway,
            Self::DescentStep,
            Self::Ground,
            Self::Plane,
            Self::Traffic,
            Self::TrafficDie,
            Self::Heading,
            Self::Retry,
            Self::Blocker,
            Self::Light(false),
            Self::Light(true),
            Self::Weather(Weather::Turbulence),
            Self::Weather(Weather::LowVisibility),
            Self::TiltDial,
            Self::Needle,
            Self::SpeedCell(Zone::Slow),
            Self::SpeedCell(Zone::Steady),
            Self::SpeedCell(Zone::Fast),
            Self::Focus,
            Self::Readout,
            Self::FuelCell,
            Self::TraineeToken,
            Self::WindCell,
            Self::Rung(false),
            Self::Rung(true),
            Self::Fault(None),
            Self::Slot(None),
        ];
        keys.extend(
            [
                Board::Panel,
                Board::Route,
                Board::Descent,
                Board::Hand,
                Board::Instruments,
                Board::Modules,
            ]
            .map(Self::Plate),
        );
        keys.extend(STATIONS.map(Self::Station));
        for seat in Seat::ALL {
            keys.push(Self::Slot(Some(seat)));
            keys.push(Self::First(seat));
            keys.extend((1..=6).map(|value| Self::Die(seat, value)));
        }
        keys.extend(MODULES.map(Self::Module));
        keys.extend(MODULES.map(Self::Badge));
        keys.extend(FaultId::ALL.map(|f| Self::Fault(Some(f))));
        keys.extend(AbilityId::ALL.map(Self::Ability));
        keys
    }
}
