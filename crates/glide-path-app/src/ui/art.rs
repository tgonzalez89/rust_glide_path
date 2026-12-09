//! Art keys and anchor names: the link between the rules and what gets drawn.
//!
//! An [`ArtKey`] names one kind of drawing (a die face, a station plate, a weather badge). The
//! code-drawn look of every key is an exhaustive `match` in the Bevy front end, so a new rule
//! variant does not compile until it has one; hand-drawn art (the skin, `ui/skin.rs`) is keyed the same
//! way. An [`Anchor`] names a spot on a board where an element sits.
//!
//! Every [`ModuleTag`] and [`AbilityId`] has a key ([`ArtKey::Module`], [`ArtKey::Ability`]),
//! so a new module or ability needs a drawing before it compiles.

use glide_path_rules::{
    AbilityId, FaultId, ModuleTag, RouteEvent, Seat, SlotId, StationKind, Weather,
};
use serde::{Deserialize, Serialize};

/// The boards the cockpit is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) enum Board {
    /// Combined control panel and instruments.
    Main,
    /// The stations and their slots.
    Panel,
    /// The approach route: segments, traffic and the runway.
    Route,
    /// Compact overview of the whole approach route.
    RouteOverview,
    /// The descent profile: altitude steps, weather, retry tokens.
    Descent,
    /// The pilot's unplaced dice.
    Hand,
    /// Tilt, speed, tokens and the numbers around them.
    Instruments,
    /// The module widgets, rule badges and ability cards.
    Modules,
    /// Artwork for the fuel track.
    Fuel,
    /// Artwork for the combined trainee board.
    Trainee,
    /// Artwork for the icy brake track.
    Icy,
    /// Artwork for the vertical fault board.
    Faults,
    /// Artwork for the wind ring.
    Wind,
    /// The main board's two track openings.
    TrackFrame,
}

impl Board {
    pub(crate) const MODULES: [Self; 5] = [
        Self::Fuel,
        Self::Trainee,
        Self::Icy,
        Self::Faults,
        Self::Wind,
    ];

    pub(crate) const fn origin(self) -> Option<Anchor> {
        match self {
            Self::Fuel | Self::Trainee | Self::Faults | Self::Wind => {
                Some(Anchor::ModuleOrigin(self))
            }
            Self::Icy => Some(Anchor::IcyOrigin),
            _ => None,
        }
    }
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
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
    /// An illustrated board image from a specific skin layer.
    BoardArtwork(usize),
    /// A route segment tile.
    RouteSegment,
    /// A complete illustrated approach track.
    ApproachTrack(usize),
    /// An illustrated scenario header.
    ScenarioArtwork(usize),
    /// An illustrated altitude track.
    AltitudeTrack(usize),
    /// A generated scenario header.
    ScenarioHeader,
    /// An invisible space over an illustrated track.
    RouteSpace,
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
    /// A die space over the combined control-panel artwork.
    MainSlot(Option<Seat>),
    // Pieces: what moves or changes.
    /// A pilot's die showing a value.
    Die(Seat, u8),
    /// Traffic tokens on a segment.
    Traffic,
    /// Penguin traffic tokens on a segment.
    Penguin,
    /// A traffic die printed on a segment (rolled when the plane arrives).
    TrafficDie,
    /// An extra Traffic die placed on the panel.
    TrafficFace(u8),
    /// A heading limit printed on a segment.
    Heading,
    /// An event printed on a route segment.
    RouteEvent(RouteEvent),
    /// A retry token.
    Retry,
    /// A blocker marker on a slot.
    Blocker,
    /// A slot's light, on or off.
    Light(bool),
    /// A lamp on the combined board.
    MainLight(bool),
    /// Opaque mask over a printed ordinary-brake indicator when Ice Brakes replaces it.
    BrakeCover,
    /// The movable switch beside a control-panel light.
    Switch,
    /// A weather badge on a descent step.
    Weather(Weather),
    /// Who places first in a round.
    First(Seat),
    /// The tilt dial's face.
    TiltDial,
    /// The tilt dial's horizon bar (turned by the tilt).
    Needle,
    /// The aircraft-shaped attitude indicator.
    Axis,
    /// The low and high aerodynamic markers.
    DragMarker(Seat),
    /// The current brake marker.
    BrakeMarker,
    /// Marker on the fuel track.
    FuelMarker,
    /// Fuel leak marker on the blocked die space.
    FuelLeakMarker,
    /// Rotating aircraft on the wind ring.
    WindPlane,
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
    TraineeToken(u8),
    /// A position of the wind dial.
    WindCell,
    /// A rung of the icy ladder, completed or not.
    Rung(bool),
    /// A fault token: revealed (`Some`) or face down.
    Fault(Option<FaultId>),
    /// An ability card.
    Ability(AbilityId),
    /// Title over an ability card.
    CardTitle,
    /// Description over an ability card.
    CardDescription,
}

/// A named spot on a board.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) enum Anchor {
    /// The whole board.
    Board,
    /// Placement of the icy board over the main board.
    IcyOrigin,
    /// Optional module-board top-left, in Main's reference coordinates.
    ModuleOrigin(Board),
    /// The current approach space in the main board.
    ApproachWindow,
    /// The current altitude space in the main board.
    DescentWindow,
    /// The illustrated track, without its header.
    ApproachArtwork,
    /// The illustrated altitude track.
    AltitudeArtwork,
    /// A generated scenario header.
    ScenarioHeader,
    /// The cropped original scenario header.
    ScenarioArtwork,
    /// A route segment (from the start; the last is the runway).
    Segment(usize),
    /// Where a segment's traffic shows.
    SegmentTraffic(usize),
    /// A single traffic token on a segment.
    SegmentTrafficPiece(usize, usize),
    /// Where a segment's printed traffic dice show.
    SegmentDice(usize),
    /// Where a segment's heading limit shows.
    SegmentHeading(usize),
    /// Route event number `k` on a segment.
    SegmentEvent(usize, usize),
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
    /// Authored mask over ordinary brake indicator `n`, used only with Ice Brakes.
    BrakeCover(u8),
    /// The switch in its off or on position.
    SlotSwitch(SlotId, bool),
    /// Die number `n` in the hand.
    HandDie(usize),
    /// The tilt dial.
    TiltDial,
    /// The tilt dial's horizon bar.
    TiltNeedle,
    /// The aircraft-shaped attitude indicator.
    Axis,
    /// Live aerodynamic and brake markers.
    LowMarker,
    HighMarker,
    BrakeMarker,
    /// Marker on the fuel track.
    FuelMarker,
    /// Aircraft on the wind ring.
    WindPlane,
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
    /// Title on ability card `n`.
    CardTitle(usize),
    /// Description on ability card `n`.
    CardDescription(usize),
    /// A pilot's die space on ability card `n`.
    CardDie(usize, Seat),
}

/// A module's name, short, for titles, badges and scenario cards.
pub(crate) const fn module_name(tag: ModuleTag) -> &'static str {
    match tag {
        ModuleTag::Fuel => "Fuel",
        ModuleTag::FuelLeak => "Fuel leak",
        ModuleTag::Trainee => "Trainee",
        ModuleTag::Wind => "Wind",
        ModuleTag::IcyRunway => "Icy runway",
        ModuleTag::SystemFaults => "System faults",
        ModuleTag::RadioSilence => "Radio silence",
        ModuleTag::Timer => "Timer",
        ModuleTag::StuckGear => "Stuck gear",
        ModuleTag::EngineOut => "Engines out",
        ModuleTag::LateClearance => "Late clearance",
    }
}

/// Every module.
pub(crate) const MODULES: [ModuleTag; 11] = [
    ModuleTag::Fuel,
    ModuleTag::FuelLeak,
    ModuleTag::Trainee,
    ModuleTag::Wind,
    ModuleTag::IcyRunway,
    ModuleTag::SystemFaults,
    ModuleTag::RadioSilence,
    ModuleTag::Timer,
    ModuleTag::StuckGear,
    ModuleTag::EngineOut,
    ModuleTag::LateClearance,
];

impl ArtKey {
    /// Every key, for the coverage report (a test checks that every key a scene uses is here).
    pub(crate) fn all() -> Vec<Self> {
        use crate::ui::layout::STATIONS;
        let mut keys = vec![
            Self::RouteSegment,
            Self::RouteSpace,
            Self::ScenarioHeader,
            Self::Runway,
            Self::DescentStep,
            Self::Ground,
            Self::Traffic,
            Self::Penguin,
            Self::TrafficDie,
            Self::CardTitle,
            Self::CardDescription,
            Self::TrafficFace(1),
            Self::TrafficFace(2),
            Self::TrafficFace(3),
            Self::TrafficFace(4),
            Self::TrafficFace(5),
            Self::TrafficFace(6),
            Self::Heading,
            Self::RouteEvent(RouteEvent::Fault),
            Self::RouteEvent(RouteEvent::RadioSilence),
            Self::Retry,
            Self::Blocker,
            Self::Light(false),
            Self::Light(true),
            Self::MainLight(false),
            Self::MainLight(true),
            Self::BrakeCover,
            Self::Switch,
            Self::Weather(Weather::Turbulence),
            Self::Weather(Weather::LowVisibility),
            Self::TiltDial,
            Self::Needle,
            Self::Axis,
            Self::BrakeMarker,
            Self::FuelMarker,
            Self::FuelLeakMarker,
            Self::WindPlane,
            Self::SpeedCell(Zone::Slow),
            Self::SpeedCell(Zone::Steady),
            Self::SpeedCell(Zone::Fast),
            Self::Focus,
            Self::Readout,
            Self::FuelCell,
            Self::WindCell,
            Self::Rung(false),
            Self::Rung(true),
            Self::Fault(None),
            Self::Slot(None),
            Self::MainSlot(None),
        ];
        keys.extend(
            [
                Board::Main,
                Board::Panel,
                Board::Route,
                Board::RouteOverview,
                Board::Descent,
                Board::Hand,
                Board::Instruments,
                Board::Modules,
                Board::Fuel,
                Board::Trainee,
                Board::Icy,
                Board::Faults,
                Board::Wind,
                Board::TrackFrame,
            ]
            .map(Self::Plate),
        );
        keys.extend(STATIONS.map(Self::Station));
        for seat in Seat::ALL {
            keys.push(Self::Slot(Some(seat)));
            keys.push(Self::MainSlot(Some(seat)));
            keys.push(Self::DragMarker(seat));
            keys.push(Self::First(seat));
            keys.extend((1..=6).map(|value| Self::Die(seat, value)));
        }
        keys.extend(MODULES.map(Self::Module));
        keys.extend((1..=6).map(Self::TraineeToken));
        keys.extend(MODULES.map(Self::Badge));
        keys.extend(FaultId::ALL.map(|f| Self::Fault(Some(f))));
        keys.extend(AbilityId::ALL.map(Self::Ability));
        keys
    }
}
