//! Saved games: where they live and who played each seat.

use std::sync::OnceLock;

use glide_path_rules::{GAME_ID, GlidePath, RULES_VERSION, Seat, SeatMap};
use tabletop_save::{Controller, GameId, SaveDir, SaveFile, SeatRecord};

use crate::setup::Pilot;

/// The saves of this game (saves from other rules versions are refused).
pub(crate) const GAME: GameId = GameId {
    id: GAME_ID,
    rules_version: RULES_VERSION,
};

/// The save folder, or why there is none (found once).
fn folder() -> &'static Result<SaveDir, String> {
    static FOLDER: OnceLock<Result<SaveDir, String>> = OnceLock::new();
    FOLDER.get_or_init(|| {
        #[cfg(not(test))]
        let dir = SaveDir::for_app(GAME_ID, GAME);
        // Give each test process a fresh scratch folder, never the player's saves.
        #[cfg(test)]
        let dir = {
            let root =
                std::env::temp_dir().join(format!("glide-path-test-saves-{}", std::process::id()));
            if let Err(error) = std::fs::remove_dir_all(&root)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                return Err(format!(
                    "cannot clean test saves {}: {error}",
                    root.display()
                ));
            }
            SaveDir::at(root, GAME)
        };
        dir.map_err(|e| e.to_string())
    })
}

/// The save folder, if there is one (see [`problem`] for why not).
pub(crate) fn dir() -> Option<SaveDir> {
    folder().as_ref().ok().cloned()
}

/// Why games can't be saved here, if they can't.
pub(crate) fn problem() -> Option<String> {
    folder()
        .as_ref()
        .err()
        .map(|e| format!("saving is off: {e}"))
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

/// Seat records for a resumed game, retaining local names and remote reconnect tickets.
pub(crate) fn seats_after_resume(
    records: &[SeatRecord<Seat>],
    pilots: &SeatMap<Pilot>,
) -> Vec<SeatRecord<Seat>> {
    Seat::ALL
        .into_iter()
        .map(|seat| {
            let saved = records
                .iter()
                .find(|record| record.seat == seat)
                .map(|record| &record.controller);
            let controller = match (pilots.get(seat), saved) {
                (Pilot::Human, Some(Controller::Local { name })) => {
                    Controller::Local { name: name.clone() }
                }
                (Pilot::Human, _) => Controller::Local { name: None },
                (Pilot::Computer(_), Some(remote @ Controller::Remote { .. })) => remote.clone(),
                (Pilot::Computer(id), _) => Controller::Ai {
                    id: (*id).to_owned(),
                },
            };
            SeatRecord { seat, controller }
        })
        .collect()
}

/// Who played each seat of a saved game here: people at this computer, or a computer pilot.
/// Remote seats count as the computer (it plays them until someone takes over). Also returns
/// a note for each seat whose pilot had to change (an unknown computer pilot, a remote player
/// awaiting a return, or a missing record).
pub(crate) fn pilots(records: &[SeatRecord<Seat>]) -> (SeatMap<Pilot>, Vec<String>) {
    let fallback = glide_path_ai::default_ai();
    let mut notes = Vec::new();
    let mut pilot = |seat| match records
        .iter()
        .find(|r| r.seat == seat)
        .map(|r| &r.controller)
    {
        Some(Controller::Local { .. }) => Pilot::Human,
        Some(Controller::Ai { id }) => {
            let ai = crate::setup::ai(id);
            if ai.id != id {
                notes.push(format!(
                    "{seat}: computer pilot '{id}' is gone; {} flies instead.",
                    ai.name
                ));
            }
            Pilot::Computer(ai.id)
        }
        Some(Controller::Remote { name, .. }) => {
            let name = name
                .as_deref()
                .filter(|name| !name.is_empty())
                .unwrap_or("A remote pilot");
            notes.push(format!(
                "{seat}: {name} is not connected; {} flies until they return.",
                fallback.name
            ));
            Pilot::Computer(fallback.id)
        }
        Some(_) => {
            notes.push(format!(
                "{seat}: saved controller is no longer available; {} flies instead.",
                fallback.name
            ));
            Pilot::Computer(fallback.id)
        }
        None => {
            notes.push(format!(
                "{seat}: the save doesn't say who flew; {} flies.",
                fallback.name
            ));
            Pilot::Computer(fallback.id)
        }
    };
    let pilots = SeatMap {
        captain: pilot(Seat::Captain),
        first_officer: pilot(Seat::FirstOfficer),
    };
    (pilots, notes)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn record(seat: Seat, controller: Controller) -> SeatRecord<Seat> {
        SeatRecord { seat, controller }
    }

    #[test]
    fn known_pilots_come_back_without_notes() {
        let records = [
            record(Seat::Captain, Controller::Local { name: None }),
            record(
                Seat::FirstOfficer,
                Controller::Ai {
                    id: "random".to_owned(),
                },
            ),
        ];
        let (pilots, notes) = pilots(&records);
        assert_eq!(pilots.captain, Pilot::Human);
        assert_eq!(pilots.first_officer, Pilot::Computer("random"));
        assert_eq!(notes, Vec::<String>::new());
    }

    #[test]
    fn a_gone_or_missing_pilot_is_replaced_and_reported() {
        let records = [record(
            Seat::Captain,
            Controller::Ai {
                id: "ace".to_owned(),
            },
        )];
        let (pilots, notes) = pilots(&records);
        let steady = glide_path_ai::default_ai();
        assert_eq!(pilots.captain, Pilot::Computer(steady.id));
        assert_eq!(pilots.first_officer, Pilot::Computer(steady.id));
        assert_eq!(notes.len(), 2);
        assert!(notes.iter().any(|n| n.contains("'ace' is gone")));
    }

    #[test]
    fn a_remote_pilot_replaced_by_the_computer_is_reported() {
        let records = [
            record(
                Seat::Captain,
                Controller::Remote {
                    name: Some("Other pilot".to_owned()),
                    ticket: Some(17),
                },
            ),
            record(Seat::FirstOfficer, Controller::Local { name: None }),
        ];
        let (_, notes) = pilots(&records);
        assert_eq!(notes.len(), 1);
        assert!(notes.iter().any(|note| note.contains("Other pilot")));
        assert!(notes.iter().any(|note| note.contains("until they return")));
    }

    #[test]
    fn resumed_seats_use_replacements_and_preserve_local_names() {
        let records = [
            record(
                Seat::Captain,
                Controller::Ai {
                    id: "removed-pilot".to_owned(),
                },
            ),
            record(
                Seat::FirstOfficer,
                Controller::Local {
                    name: Some("Alex".to_owned()),
                },
            ),
        ];
        let fallback = glide_path_ai::default_ai();
        let pilots = SeatMap {
            captain: Pilot::Computer(fallback.id),
            first_officer: Pilot::Human,
        };
        assert_eq!(
            seats_after_resume(&records, &pilots),
            [
                record(
                    Seat::Captain,
                    Controller::Ai {
                        id: fallback.id.to_owned()
                    }
                ),
                record(
                    Seat::FirstOfficer,
                    Controller::Local {
                        name: Some("Alex".to_owned())
                    }
                )
            ]
        );
    }

    #[test]
    fn resumed_remote_seats_keep_their_reconnect_ticket() {
        let records = [
            record(
                Seat::Captain,
                Controller::Remote {
                    name: Some("Other pilot".to_owned()),
                    ticket: Some(17),
                },
            ),
            record(Seat::FirstOfficer, Controller::Local { name: None }),
        ];
        let fallback = glide_path_ai::default_ai();
        let pilots = SeatMap {
            captain: Pilot::Computer(fallback.id),
            first_officer: Pilot::Human,
        };
        assert_eq!(seats_after_resume(&records, &pilots), records);
    }

    #[test]
    fn seats_and_pilots_round_trip() {
        let steady = Pilot::Computer(glide_path_ai::default_ai().id);
        for (captain, first_officer) in [
            (Pilot::Human, steady),
            (steady, Pilot::Human),
            (Pilot::Human, Pilot::Human),
            (steady, Pilot::Computer("random")),
        ] {
            let crew = SeatMap {
                captain,
                first_officer,
            };
            assert_eq!(pilots(&seats(&crew)), (crew, Vec::new()));
        }
    }
}
