//! Starting a game: local, hosted or joined, or going on with a saved one. Runs on a
//! background thread so the terminal can cancel while waiting for the other pilot.

use std::time::Duration;

use glide_path_ai::{ais, default_ai};
use glide_path_rules::{GlidePath, NETWORK_ID, Scenario, Seat, SeatMap};
use tabletop_net::{Encoding, NetConfig};
use tabletop_save::{SaveFile, SharedSeats, shared_seats};
use tabletop_session::{
    AiProfile, SeatHandle, Session, find_ai_or, resume_session, spawn_session_with,
};
use tabletop_table::ShareInfo;
pub(crate) use tabletop_table::setup::LeavePolicy;
use tabletop_table::setup::{
    HostOptions, JoinTarget, Online, SetupCtx, SetupResult, Started, autosave,
};

use crate::saves;

/// Pings every 5 s; a pilot who loses the connection has 30 s to come back (the client
/// reconnects on its own) before they count as having left. Updates after the first only
/// carry what changed.
const NET: NetConfig = NetConfig {
    heartbeat: Some(NetConfig::DEFAULT_HEARTBEAT),
    reconnect: Some(Duration::from_secs(30)),
    encoding: Encoding::Patch,
};

/// How Glide Path is played over the network.
pub(crate) const ONLINE: Online = Online {
    game_id: NETWORK_ID,
    game_name: "Glide Path",
    net: NET,
};

/// Who flies a seat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pilot {
    /// Someone at this computer.
    Human,
    /// This computer pilot (its id).
    Computer(&'static str),
}

/// The computer pilot with this id (the default one if it is unknown).
pub(crate) fn ai(id: &str) -> AiProfile<GlidePath> {
    find_ai_or(ais(), id, default_ai())
}

/// A request to start a game.
#[derive(Debug, Clone)]
pub(crate) enum Launch {
    /// Both seats at this computer (people or computer pilots).
    Local {
        /// The scenario.
        scenario: Box<Scenario>,
        /// Who flies each seat.
        pilots: SeatMap<Pilot>,
        /// RNG seed.
        seed: u64,
        /// Pause before computer moves.
        delay: Duration,
    },
    /// Host: wait for the other pilot.
    Host {
        /// The scenario.
        scenario: Box<Scenario>,
        /// The host's seat.
        seat: Seat,
        /// Port to listen on.
        port: u16,
        /// RNG seed.
        seed: u64,
        /// Pause before computer moves (after a takeover).
        delay: Duration,
        /// What happens if the other pilot leaves.
        leave: LeavePolicy,
        /// Pilots may take moves back if both agree.
        takebacks: bool,
    },
    /// Join a hosted game.
    Join {
        /// Host address.
        address: String,
        /// Host port.
        port: u16,
        /// Your name, for the host.
        name: String,
    },
    /// Go on with a saved local game.
    Resume {
        /// The save.
        file: Box<SaveFile<GlidePath>>,
        /// Pause before computer moves.
        delay: Duration,
    },
    /// Go on with a saved hosted game once the other pilot is back.
    ResumeHosted {
        /// The save.
        file: Box<SaveFile<GlidePath>>,
        /// Port to listen on.
        port: u16,
        /// Pause before computer moves.
        delay: Duration,
        /// What happens if the other pilot leaves.
        leave: LeavePolicy,
        /// Pilots may take moves back if both agree.
        takebacks: bool,
    },
}

impl Launch {
    /// Whether the game can start before the other pilot is back (the computer flies for
    /// them).
    pub(crate) const fn can_start_early(&self) -> bool {
        matches!(self, Self::ResumeHosted { .. })
    }

    /// The addresses to tell the other pilot, when hosting.
    pub(crate) fn share_info(&self) -> Option<ShareInfo> {
        match *self {
            Self::Host { port, .. } | Self::ResumeHosted { port, .. } => {
                Some(ShareInfo::start(port))
            }
            _ => None,
        }
    }
}

/// The seats played here. Dropping it ends the game (or leaves it, when joined).
pub(crate) type Table = tabletop_table::Table<GlidePath>;

/// A game being set up in the background, with progress messages to show.
pub(crate) type Pending = tabletop_table::setup::Pending<GlidePath>;

/// Start setting up `launch` in the background.
pub(crate) fn spawn(launch: Launch) -> Pending {
    Pending::spawn(move |setup| start(launch, setup))
}

fn start(launch: Launch, setup: &SetupCtx) -> SetupResult<GlidePath> {
    match launch {
        Launch::Local {
            scenario,
            pilots,
            seed,
            delay,
        } => {
            let local = NewLocal {
                seats: shared_seats(saves::seats(&pilots)),
                name: saves::describe(&scenario.name, &pilots),
            };
            let (session, handles) = spawn_session_with::<GlidePath>(
                *scenario,
                seed,
                autosave(saves::dir(), false, &local.name, &local.seats),
            )
            .map_err(|e| e.to_string())?;
            Ok(Some(local_table(session, handles, &pilots, local, delay)))
        }
        Launch::Resume { file, delay } => resume(&file, delay, setup),
        Launch::Host {
            scenario,
            seat,
            port,
            seed,
            delay,
            leave,
            takebacks,
        } => host(
            *scenario,
            (seat, seed),
            &host_options(port, delay, leave, takebacks),
            setup,
        ),
        Launch::ResumeHosted {
            mut file,
            port,
            delay,
            leave,
            takebacks,
        } => resume_hosted(
            &mut file,
            &host_options(port, delay, leave, takebacks),
            setup,
        ),
        Launch::Join {
            address,
            port,
            name,
        } => {
            setup.say(format!(
                "Connecting to {address}:{port}... (press Enter to cancel)"
            ));
            let target = JoinTarget {
                address,
                port,
                name,
            };
            let joined = ONLINE.join(&target, saves::dir(), Duration::ZERO, setup)?;
            Ok(joined.map(|(mut table, me)| {
                table.attach(me, None);
                table
            }))
        }
    }
}

/// How a hosted game runs.
fn host_options(
    port: u16,
    delay: Duration,
    leave: LeavePolicy,
    takebacks: bool,
) -> HostOptions<GlidePath> {
    HostOptions {
        port,
        delay,
        leave,
        takebacks,
        substitute: Some(default_ai()),
        saves: saves::dir(),
    }
}

/// Host a game: wait for the other pilot, then start (so nobody waits on a clock).
fn host(
    scenario: Scenario,
    (seat, seed): (Seat, u64),
    options: &HostOptions<GlidePath>,
    setup: &SetupCtx,
) -> SetupResult<GlidePath> {
    setup.say("Waiting for the other pilot... (press Enter to cancel)".to_owned());
    let hosted = ONLINE.host(options, 1, setup, |guests| {
        // The other seat counts as the computer's until the guest has it.
        let mut pilots = SeatMap {
            captain: Pilot::Computer(default_ai().id),
            first_officer: Pilot::Computer(default_ai().id),
        };
        *pilots.get_mut(seat) = Pilot::Human;
        let seats = shared_seats(saves::seats(&pilots));
        let guest = guests.first().map_or("", |g| g.name());
        let name = saves::describe_hosted(&scenario.name, guest);
        let (session, handles) =
            spawn_session_with::<GlidePath>(scenario, seed, options.session_options(&name, &seats))
                .map_err(|e| e.to_string())?;
        let (local, remote) = handles.into_iter().partition(|h| h.seat() == seat);
        Ok(Started {
            session,
            seats,
            remote,
            local,
        })
    })?;
    let Some((mut table, local)) = hosted else {
        return Ok(None);
    };
    for handle in local {
        table.attach(handle, None);
    }
    Ok(Some(table))
}

/// Go on with a saved hosted game once the other pilot is back (or without them, when the
/// player starts now: the computer flies for them until they take over).
fn resume_hosted(
    file: &mut SaveFile<GlidePath>,
    options: &HostOptions<GlidePath>,
    setup: &SetupCtx,
) -> SetupResult<GlidePath> {
    let me = saves::host_seat(file).ok_or(
        "This hosted save has no seat played at this computer, so it can't be continued here. \
         Delete it from the saved games, or host a new game.",
    )?;
    let (pilots, notes) = saves::pilots(&file.seats);
    for note in notes {
        setup.say(note);
    }
    file.seats = saves::seats_after_resume(&file.seats, &pilots);
    let Some((mut table, local)) = ONLINE.resume_hosted(file, options, setup)? else {
        return Ok(None);
    };
    for handle in local {
        let seat = handle.seat();
        match pilots.get(seat) {
            _ if seat == me => table.attach(handle, None),
            Pilot::Computer(id) => table.attach(handle, Some(ai(id))),
            Pilot::Human => table.attach(handle, Some(default_ai())),
        }
    }
    Ok(Some(table))
}

/// Go on with a saved local game.
fn resume(file: &SaveFile<GlidePath>, delay: Duration, setup: &SetupCtx) -> SetupResult<GlidePath> {
    let (pilots, notes) = saves::pilots(&file.seats);
    for note in notes {
        setup.say(note);
    }
    let seats = saves::seats_after_resume(&file.seats, &pilots);
    let local = NewLocal {
        seats: shared_seats(seats),
        name: if file.header.name.is_empty() {
            saves::describe(&file.replay.config().name, &pilots)
        } else {
            file.header.name.clone()
        },
    };
    let (session, handles) = resume_session(
        &file.replay,
        file.header.paused_at,
        autosave(saves::dir(), false, &local.name, &local.seats),
    )
    .map_err(|e| format!("This save cannot be continued: {e}"))?;
    Ok(Some(local_table(session, handles, &pilots, local, delay)))
}

/// A local game's saving details.
struct NewLocal {
    seats: SharedSeats<Seat>,
    name: String,
}

/// People at the human seats, computer pilots at the others. With nobody at this computer,
/// the game is shown through the first seat's eyes.
fn local_table(
    session: Session<GlidePath>,
    handles: Vec<SeatHandle<GlidePath>>,
    pilots: &SeatMap<Pilot>,
    local: NewLocal,
    delay: Duration,
) -> Table {
    let mut table = Table::local(session, local.seats, local.name, saves::dir(), delay);
    for handle in handles {
        match pilots.get(handle.seat()) {
            Pilot::Human => table.attach(handle, None),
            Pilot::Computer(id) => {
                let handle = table.follow(handle);
                table.attach(handle, Some(ai(id)));
            }
        }
    }
    table
}

#[cfg(test)]
pub(crate) mod tests {
    use std::thread;
    use std::time::Instant;

    use glide_path_rules::{Catalogue, Outcome};
    use tabletop_core::choice::all_actions;
    use tabletop_save::{Controller, Slot};
    use tabletop_session::{SeatStatus, Strategy};
    use tabletop_table::Model;

    use super::*;

    const LIMIT: Duration = Duration::from_secs(60);
    const TICK: Duration = Duration::from_millis(5);

    pub(crate) fn scenario() -> Result<Scenario, String> {
        let catalogue =
            Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
                .map_err(|e| e.to_string())?;
        catalogue.scenario("S00").map_err(|e| e.to_string())
    }

    /// Wait for each pending setup to finish, in order.
    pub(crate) fn ready(pending: &[&Pending]) -> Result<Vec<Table>, String> {
        let start = Instant::now();
        let mut tables: Vec<Option<Table>> = pending.iter().map(|_| None).collect();
        while tables.iter().any(Option::is_none) {
            for (slot, pending) in tables.iter_mut().zip(pending) {
                if slot.is_none()
                    && let Some(result) = pending.poll()
                {
                    *slot = Some(result?.ok_or("setup was cancelled")?);
                }
            }
            if start.elapsed() > LIMIT {
                return Err("setup took too long".to_owned());
            }
            thread::sleep(TICK);
        }
        Ok(tables.into_iter().flatten().collect())
    }

    /// The first legal action: never rerolls, so the game does not depend on which pilot
    /// acts first when both may.
    fn first_action(view: &glide_path_rules::CockpitView) -> Option<glide_path_rules::Action> {
        all_actions(view).into_iter().next()
    }

    /// Play every table's seats with [`first_action`] until each knows the outcome.
    fn fly(tables: &[Table]) -> Result<Vec<Outcome>, String> {
        let start = Instant::now();
        let mut models: Vec<(Model<GlidePath>, u64)> =
            tables.iter().map(|_| (Model::default(), 0)).collect();
        loop {
            for (table, (model, acted)) in tables.iter().zip(&mut models) {
                model.poll(table);
                for handle in table.controlled() {
                    let action = model
                        .view_of(handle.seat())
                        .filter(|_| model.seq() != *acted)
                        .and_then(first_action);
                    if let Some(action) = action {
                        handle.submit(action).map_err(|e| e.to_string())?;
                        *acted = model.seq();
                    }
                }
            }
            if models.iter().all(|(model, _)| model.is_over()) {
                return models
                    .iter()
                    .map(|(model, _)| {
                        model
                            .outcome()
                            .cloned()
                            .ok_or_else(|| model.ended_text().unwrap_or_default())
                    })
                    .collect();
            }
            if start.elapsed() > LIMIT {
                return Err("the game took too long".to_owned());
            }
            thread::sleep(TICK);
        }
    }

    /// A pilot that always takes [`first_action`].
    struct First;

    impl Strategy<GlidePath> for First {
        fn choose(
            &mut self,
            view: &glide_path_rules::CockpitView,
            _status: &SeatStatus<GlidePath>,
        ) -> Option<glide_path_rules::Action> {
            first_action(view)
        }
    }

    /// The same game played by [`first_action`] without any session or network.
    fn reference(scenario: &Scenario, seed: u64) -> Result<Outcome, String> {
        let mut pilots = SeatMap {
            captain: First,
            first_officer: First,
        };
        glide_path_ai::play(scenario, seed, &mut pilots)?
            .view(Seat::Captain)
            .outcome()
            .cloned()
            .ok_or_else(|| "no outcome".to_owned())
    }

    #[test]
    fn computer_pilots_finish_a_local_game() -> Result<(), String> {
        let computer = Pilot::Computer(default_ai().id);
        let pending = spawn(Launch::Local {
            scenario: Box::new(scenario()?),
            pilots: SeatMap {
                captain: computer,
                first_officer: computer,
            },
            seed: 3,
            delay: Duration::ZERO,
        });
        let tables = ready(&[&pending])?;
        assert!(tables.iter().all(|t| t.controlled().is_empty()));
        assert_eq!(fly(&tables)?.len(), 1);
        Ok(())
    }

    #[test]
    fn a_pilot_starts_and_leaves_a_local_game() -> Result<(), String> {
        let pending = spawn(Launch::Local {
            scenario: Box::new(scenario()?),
            pilots: SeatMap {
                captain: Pilot::Human,
                first_officer: Pilot::Human,
            },
            seed: 4,
            delay: Duration::ZERO,
        });
        let tables = ready(&[&pending])?;
        for table in &tables {
            assert_eq!(table.controlled().len(), 2);
            let _ = table.leave();
        }
        Ok(())
    }

    #[test]
    fn a_hosted_game_ends_like_a_local_one() -> Result<(), String> {
        let listener =
            std::net::TcpListener::bind(("127.0.0.1", 0)).map_err(|error| error.to_string())?;
        let port = listener
            .local_addr()
            .map_err(|error| error.to_string())?
            .port();
        drop(listener);
        let seed = 11;
        let host = spawn(Launch::Host {
            scenario: Box::new(scenario()?),
            seat: Seat::FirstOfficer,
            port,
            seed,
            delay: Duration::ZERO,
            leave: LeavePolicy::at(0),
            takebacks: false,
        });
        let guest = spawn(Launch::Join {
            address: "127.0.0.1".to_owned(),
            port,
            name: "Guest".to_owned(),
        });
        let tables = ready(&[&host, &guest])?;
        let seats: Vec<Vec<Seat>> = tables
            .iter()
            .map(|t| t.controlled().iter().map(SeatHandle::seat).collect())
            .collect();
        assert_eq!(seats, [[Seat::FirstOfficer], [Seat::Captain]]);
        let expected = reference(&scenario()?, seed)?;
        assert_eq!(fly(&tables)?, [expected.clone(), expected]);
        Ok(())
    }

    /// A local game of S00 for two people at this computer, started.
    pub(crate) fn two_people(seed: u64) -> Result<Table, String> {
        two_people_with_ability(seed, None)
    }

    pub(crate) fn two_people_with_ability(
        seed: u64,
        ability: Option<glide_path_rules::AbilityId>,
    ) -> Result<Table, String> {
        let mut scenario = scenario()?;
        if let Some(ability) = ability {
            scenario.abilities = 1;
            scenario.chosen = vec![ability];
        }
        let pending = spawn(Launch::Local {
            scenario: Box::new(scenario),
            pilots: SeatMap {
                captain: Pilot::Human,
                first_officer: Pilot::Human,
            },
            seed,
            delay: Duration::ZERO,
        });
        ready(&[&pending])?
            .pop()
            .ok_or_else(|| "no table".to_owned())
    }

    /// Poll `model` until `done` holds.
    pub(crate) fn settle(
        table: &Table,
        model: &mut Model<GlidePath>,
        done: impl Fn(&Model<GlidePath>) -> bool,
    ) -> Result<(), String> {
        let start = Instant::now();
        loop {
            model.poll(table);
            if done(model) {
                return Ok(());
            }
            if start.elapsed() > LIMIT {
                return Err("the table never got there".to_owned());
            }
            thread::sleep(TICK);
        }
    }

    /// Both pilots say they are ready.
    pub(crate) fn brief(table: &Table) -> Result<(), String> {
        for handle in table.controlled() {
            handle
                .submit(glide_path_rules::Action::Ready)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    #[test]
    fn a_saved_game_resumes_where_it_stopped() -> Result<(), String> {
        let name = unique_save_name("resume where stopped")?;
        let placing = |m: &Model<GlidePath>| {
            m.view_of(Seat::Captain)
                .is_some_and(|v| matches!(v.phase, glide_path_rules::Phase::Placement { .. }))
        };
        let table = two_people(6)?;
        brief(&table)?;
        let mut model = Model::default();
        settle(&table, &mut model, placing)?;
        let before = model.view_of(Seat::Captain).cloned();
        assert!(table.save(&name).starts_with("Saved"));
        let _ = table.leave();

        let dir = saves::dir().ok_or("no save folder")?;
        let file = dir
            .load::<GlidePath>(&Slot::Named(name.clone()))
            .map_err(|e| e.to_string())?;
        assert_eq!(
            saves::pilots(&file.seats),
            (
                SeatMap {
                    captain: Pilot::Human,
                    first_officer: Pilot::Human
                },
                Vec::new()
            )
        );
        let resumed = ready(&[&spawn(Launch::Resume {
            file: Box::new(file),
            delay: Duration::ZERO,
        })])?
        .pop()
        .ok_or("no table")?;
        let mut model = Model::default();
        settle(&resumed, &mut model, placing)?;
        assert_eq!(model.view_of(Seat::Captain).cloned(), before);
        let _ = resumed.leave();
        dir.delete(&Slot::Named(name))
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    #[test]
    fn a_replaced_pilot_id_is_used_by_the_next_save() -> Result<(), String> {
        let name = unique_save_name("resume replacement")?;
        let table = two_people(23)?;
        if !table.save(&name).starts_with("Saved") {
            return Err("the initial game was not saved".to_owned());
        }
        let _ = table.leave();

        let dir = saves::dir().ok_or("no save folder")?;
        let mut file = dir
            .load::<GlidePath>(&Slot::Named(name.clone()))
            .map_err(|error| error.to_string())?;
        let captain = file
            .seats
            .iter_mut()
            .find(|record| record.seat == Seat::Captain)
            .ok_or("no Captain record")?;
        captain.controller = Controller::Ai {
            id: "removed-pilot".to_owned(),
        };
        let resumed = ready(&[&spawn(Launch::Resume {
            file: Box::new(file),
            delay: Duration::ZERO,
        })])?
        .into_iter()
        .next()
        .ok_or("no resumed table")?;
        let steady = default_ai();
        if !resumed.save(&name).starts_with("Saved") {
            return Err("the resumed game was not saved".to_owned());
        }
        let saved = dir
            .load::<GlidePath>(&Slot::Named(name.clone()))
            .map_err(|error| error.to_string())?;
        let controller = saved
            .seats
            .iter()
            .find(|record| record.seat == Seat::Captain)
            .map(|record| &record.controller);
        assert_eq!(
            controller,
            Some(&Controller::Ai {
                id: steady.id.to_owned()
            })
        );
        let _ = resumed.leave();
        dir.delete(&Slot::Named(name))
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    fn unique_save_name(label: &str) -> Result<String, String> {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_nanos();
        Ok(format!("{label} {}-{unique}", std::process::id()))
    }
}
