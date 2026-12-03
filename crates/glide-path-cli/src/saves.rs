//! Saved games: where they live and who played each seat.

use glide_path_rules::{GlidePath, Seat, SeatMap};
use tabletop_save::{Controller, GameId, SaveDir, SaveFile, SeatRecord};

use crate::setup::Pilot;

/// The saves of this game. Bump `rules_version` when a rules change makes old replays play
/// differently.
pub(crate) const GAME: GameId = GameId {
    id: crate::setup::GAME_ID,
    rules_version: 1,
};

/// The save folder, if the system has one.
#[cfg(not(test))]
pub(crate) fn dir() -> Option<SaveDir> {
    SaveDir::for_app("glide-path", GAME).ok()
}

/// Tests save to a scratch folder, not the player's.
#[cfg(test)]
pub(crate) fn dir() -> Option<SaveDir> {
    SaveDir::at(std::env::temp_dir().join("glide-path-test-saves"), GAME).ok()
}

/// Seat records for these pilots.
pub(crate) fn seats(pilots: &SeatMap<Pilot>) -> Vec<SeatRecord<Seat>> {
    Seat::ALL
        .into_iter()
        .map(|seat| SeatRecord {
            seat,
            controller: match pilots.get(seat) {
                Pilot::Human => Controller::Local { name: None },
                Pilot::Computer(id) => Controller::Ai {
                    id: (*id).to_owned(),
                },
            },
        })
        .collect()
}

/// Who played each seat of a saved game here: people at this computer, or a computer pilot.
/// Remote seats count as the computer (it plays them until someone takes over).
pub(crate) fn pilots(records: &[SeatRecord<Seat>]) -> SeatMap<Pilot> {
    let pilot = |seat| match records
        .iter()
        .find(|r| r.seat == seat)
        .map(|r| &r.controller)
    {
        Some(Controller::Local { .. }) => Pilot::Human,
        Some(Controller::Ai { id }) => Pilot::Computer(crate::setup::ai(id).id),
        _ => Pilot::Computer(glide_path_ai::default_ai().id),
    };
    SeatMap {
        captain: pilot(Seat::Captain),
        first_officer: pilot(Seat::FirstOfficer),
    }
}

/// The seat the host played in a saved hosted game.
pub(crate) fn host_seat(file: &SaveFile<GlidePath>) -> Option<Seat> {
    file.seats
        .iter()
        .find(|record| matches!(record.controller, Controller::Local { .. }))
        .map(|record| record.seat)
}

/// A name for a local game's autosave.
pub(crate) fn describe(scenario: &str, pilots: &SeatMap<Pilot>) -> String {
    let crew = match (pilots.captain, pilots.first_officer) {
        (Pilot::Human, Pilot::Human) => "two pilots",
        (Pilot::Human, Pilot::Computer(_)) | (Pilot::Computer(_), Pilot::Human) => {
            "you and the computer"
        }
        (Pilot::Computer(_), Pilot::Computer(_)) => "computer pilots",
    };
    format!("{scenario}, {crew}")
}

/// A name for a hosted game's autosave.
pub(crate) fn describe_hosted(scenario: &str, guest: &str) -> String {
    if guest.is_empty() {
        format!("{scenario}, hosted")
    } else {
        format!("{scenario}, with {guest}")
    }
}
