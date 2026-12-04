//! The game screen: narrate events, show the cockpit and the choices of whoever acts.
//!
//! With both seats at this computer (hot-seat), the screen asks to pass the keyboard before
//! showing the other pilot's dice, and private events are not narrated.

use std::time::Duration;

use glide_path_rules::{Action, CockpitView, Event, GlidePath, Seat, Step};
use tabletop_core::choice::{ActionTree, Choice, ChoicePath, Picked};
use tabletop_menu::cli::{InputClosed, Keyboard, prompt};
use tabletop_session::{Ask, Notice, SeatHandle};
use tabletop_table::{Happening, LEFT_GAME, Model};

use super::render;
use crate::setup::Table;

const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Who is at this computer, and whose eyes the narration uses.
struct Crew {
    /// The seats played here.
    seats: Vec<Seat>,
    /// The seat whose events are narrated (`None`: the watched seat).
    narrator: Option<Seat>,
}

impl Crew {
    const fn hot_seat(&self) -> bool {
        self.seats.len() > 1
    }
}

/// Play until the game ends or the player leaves. Returns the result text, or `None` if input
/// ended.
pub(crate) fn play(table: &Table, keyboard: &Keyboard) -> std::io::Result<Option<String>> {
    let seats: Vec<Seat> = table.controlled().iter().map(SeatHandle::seat).collect();
    let crew = Crew {
        narrator: seats.first().copied(),
        seats,
    };
    intro(table, &crew);
    let mut model = Model::default();
    // The seat whose choices are shown, and the last one shown the cockpit (hot-seat).
    let mut acting: Option<Seat> = None;
    let mut shown_to: Option<Seat> = None;
    let mut prompted = 0;
    let mut warned = false;
    // The choices made so far towards an action (a die, then a slot, then Focus).
    let mut path: ChoicePath<Step> = ChoicePath::new();
    let mut path_seq = 0;

    loop {
        if let Some(result) = narrate(table, &mut model, &mut prompted, &crew) {
            return Ok(Some(result));
        }

        let next = next_actor(&model, &crew.seats, acting);
        if next != acting {
            acting = next;
            path.reset();
            prompted = 0;
            if let Some(seat) = next
                && crew.hot_seat()
                && shown_to != Some(seat)
            {
                if !pass_to(table, seat, model.is_paused(), keyboard)? {
                    return Ok(None);
                }
                shown_to = Some(seat);
            }
        }
        // A new state starts the choice over.
        if model.seq() != path_seq {
            path.reset();
            path_seq = model.seq();
        }
        let view = acting.and_then(|seat| model.view_of(seat));
        let choices = view.map_or_default(|view| path.options(view));
        if let Some(view) = view
            && !choices.is_empty()
            && !model.is_paused()
        {
            let left = model.time_left().map(|left| left.as_secs());
            if prompted != model.seq() {
                show(view, &choices, path.steps());
                let time = left.map_or_else(String::new, |s| format!(" ({s} s left)"));
                prompt(&format!("{}, your choice{time}: ", view.me))?;
                prompted = model.seq();
                warned = false;
            } else if !warned && left.is_some_and(|s| s < 5) {
                println!("\n  ! Hurry: less than 5 seconds left.");
                prompt("Your choice: ")?;
                warned = true;
            }
        }

        let line = match keyboard.line_within(POLL_INTERVAL) {
            Ok(Some(line)) => line,
            Ok(None) => continue,
            Err(InputClosed) => return Ok(None),
        };
        match command(table, &line, &mut model, keyboard)? {
            Some(Command::Leave(result)) => return Ok(Some(result)),
            Some(Command::Closed) => return Ok(None),
            Some(Command::Handled) => {
                prompted = 0;
                continue;
            }
            None => {}
        }
        if model.is_paused() {
            println!("  The game is paused ('p' goes on).");
            continue;
        }
        if line.eq_ignore_ascii_case("b") {
            if path.back() {
                prompted = 0;
            } else {
                println!("  Nothing to go back to.");
            }
            continue;
        }
        let picked = line
            .parse::<usize>()
            .ok()
            .and_then(|n| n.checked_sub(1))
            .zip(acting.and_then(|seat| model.view_of(seat)))
            .and_then(|(index, view)| path.pick(view, index));
        match picked {
            Some(Picked::Action(action)) => submit(table, acting, action),
            Some(Picked::Deeper) => prompted = 0,
            None if choices.is_empty() => {
                println!("  Nothing to do right now. ('q' leaves the game)");
            }
            None => {
                println!("  Type a number from 1 to {}.", choices.len());
                prompted = 0;
            }
        }
    }
}

/// Hot-seat: clear the screen (the last pilot's dice are on it), then ask to hand the keyboard
/// to `seat` before showing their dice. The game is paused meanwhile, so the hand-over takes
/// none of the round's time. `false` if input ended.
fn pass_to(table: &Table, seat: Seat, paused: bool, keyboard: &Keyboard) -> std::io::Result<bool> {
    // Clear the screen and the scrollback, and move to the top.
    print!("\x1B[2J\x1B[3J\x1B[H");
    if !paused {
        table.set_paused(true);
    }
    prompt(&format!(
        "\n--- Pass to {seat}. Press Enter when only {seat} is looking. ---"
    ))?;
    let went_on = keyboard.line().is_some();
    if !paused {
        table.set_paused(false);
    }
    Ok(went_on)
}

/// Send `action` for the seat `acting`.
fn submit(table: &Table, acting: Option<Seat>, action: Action) {
    if let Some(handle) = table.controlled().iter().find(|h| Some(h.seat()) == acting) {
        // A closed session shows up as the game ending on the next poll.
        let _ = handle.submit(action);
    }
}

fn intro(table: &Table, crew: &Crew) {
    match crew.seats.as_slice() {
        [] => println!("\nThe computer pilots fly; you watch. 'q' leaves the game."),
        [seat] => println!(
            "\nYou are {seat}. Type the number of a choice; 'b' goes back a step, 'q' leaves \
             the game."
        ),
        _ => println!(
            "\nBoth pilots are at this computer. Type the number of a choice; 'b' goes back a \
             step, 'q' leaves the game."
        ),
    }
    if table.is_local() {
        println!(
            "'u' takes back a move, 'r' plays it again, 'p' pauses or goes on, 's' saves the \
             game."
        );
    } else {
        println!(
            "'u' asks to take back your move, 'r' plays it again, 'p' asks for a pause, 's' \
             asks to save and stop, 'y' or 'n' answers the other pilot's requests."
        );
    }
}

/// The seat played here that should act now: `current` while it still has choices, else
/// the first seat that has some.
fn next_actor(model: &Model<GlidePath>, seats: &[Seat], current: Option<Seat>) -> Option<Seat> {
    if model.outcome().is_some() {
        return None;
    }
    let can_act = |seat: &Seat| {
        model
            .view_of(*seat)
            .is_some_and(|view| !view.options(&[]).is_empty())
    };
    current
        .filter(can_act)
        .or_else(|| seats.iter().copied().find(can_act))
}

/// What a typed command did.
enum Command {
    /// Carried out.
    Handled,
    /// The player left the game, with this result.
    Leave(String),
    /// Input ended.
    Closed,
}

/// Carry out `line` if it is a command (`None` if it is not).
fn command(
    table: &Table,
    line: &str,
    model: &mut Model<GlidePath>,
    keyboard: &Keyboard,
) -> std::io::Result<Option<Command>> {
    let local = table.is_local();
    let paused = model.is_paused();
    let key = line.to_ascii_lowercase();
    let message = match key.as_str() {
        "q" => return Ok(Some(Command::Leave(leave(table)))),
        "u" => table.undo(),
        "r" => table.redo(),
        "p" if local => {
            table.set_paused(!paused);
            None
        }
        "p" => table.ask(if paused { Ask::Resume } else { Ask::Pause }),
        "s" if local => {
            if !save(table, paused, keyboard)? {
                return Ok(Some(Command::Closed));
            }
            None
        }
        "s" => table.ask(Ask::Stop),
        "y" | "n" => match model.take_request(table) {
            Some(id) => {
                table.answer(id, key == "y");
                None
            }
            None => Some("Nobody is asking anything.".to_owned()),
        },
        _ => return Ok(None),
    };
    if let Some(message) = message {
        println!("  {message}");
    }
    Ok(Some(Command::Handled))
}

/// The player leaves the game: say how to pick it up again, if it can be.
fn leave(table: &Table) -> String {
    if let Some(hint) = table.leave() {
        println!("{hint}");
    }
    LEFT_GAME.to_owned()
}

/// Ask for a name and save the game (paused meanwhile). `false` if input ended.
fn save(table: &Table, paused: bool, keyboard: &Keyboard) -> std::io::Result<bool> {
    if !paused {
        table.set_paused(true);
    }
    let suggested = table.save_name();
    prompt(&format!("Save as (Enter: \"{suggested}\"): "))?;
    let Some(line) = keyboard.line() else {
        return Ok(false);
    };
    let name = if line.is_empty() { suggested } else { line };
    println!("  {}", table.save(&name));
    if !paused {
        table.set_paused(false);
    }
    Ok(true)
}

/// Apply every pending update, narrating events. Returns the result text once the game is
/// over (or the connection is gone).
fn narrate(
    table: &Table,
    model: &mut Model<GlidePath>,
    prompted: &mut u64,
    crew: &Crew,
) -> Option<String> {
    for happening in model.poll(table) {
        match happening {
            Happening::State { source, events } if source == crew.narrator => {
                for event in events.iter().filter(|e| shown(e, crew)) {
                    println!("  {event}");
                }
            }
            Happening::State { .. } | Happening::Closed => {}
            Happening::Rejected(error) => {
                println!("  ! {error}");
                *prompted = 0;
            }
            Happening::Notice(notice) => {
                if let Notice::Proposed { by, .. } = &notice
                    && !table.is_mine(*by)
                {
                    println!("  * {notice} Type 'y' to agree or 'n' to refuse.");
                } else {
                    println!("  * {notice}");
                }
                *prompted = 0;
            }
        }
    }
    let text = if let Some(outcome) = model.outcome() {
        table.forget_ticket();
        outcome.to_string()
    } else {
        model.ended_text()?
    };
    println!("\n{text}");
    Some(text)
}

/// Whether to narrate `event`: a pilot's unplaced dice only show on their cockpit in hot-seat
/// games (the other pilot may be looking), and the game's end is announced separately.
fn shown(event: &Event, crew: &Crew) -> bool {
    if crew.hot_seat() && event.reveals_hand().is_some() {
        return false;
    }
    !matches!(event, Event::GameOver(_))
}

fn show(view: &CockpitView, choices: &[Choice<Step, Action>], path: &[Step]) {
    if path.is_empty() {
        println!();
        for line in render::cockpit(view) {
            println!("{line}");
        }
    } else {
        let so_far: Vec<String> = path.iter().map(ToString::to_string).collect();
        println!("\n{}", so_far.join(" "));
    }
    for (number, choice) in (1..).zip(choices) {
        println!("  {number}) {}", choice.step());
    }
    if !path.is_empty() {
        println!("  b) back");
    }
}

#[cfg(test)]
mod tests {
    use glide_path_rules::{Die, DieId};

    use super::*;
    use crate::setup::tests::{brief, settle, two_people};

    const CPT: Seat = Seat::Captain;
    const FO: Seat = Seat::FirstOfficer;

    #[test]
    fn hot_seat_never_narrates_a_hand() {
        let die = Die {
            id: DieId(0),
            value: 5,
        };
        let hidden = [
            Event::DiceRolled {
                seat: Seat::Captain,
                dice: vec![die],
            },
            Event::Rerolled {
                seat: Seat::Captain,
                dice: vec![die],
            },
            Event::DieTurned {
                seat: Seat::Captain,
                die,
            },
        ];
        let both = Crew {
            seats: Seat::ALL.to_vec(),
            narrator: Some(Seat::Captain),
        };
        let one = Crew {
            seats: vec![Seat::Captain],
            narrator: Some(Seat::Captain),
        };
        for event in &hidden {
            assert!(!shown(event, &both), "{event}");
            assert!(shown(event, &one), "{event}");
        }
        assert!(shown(&Event::RetryCollected, &both));
    }

    #[test]
    fn the_seat_with_choices_acts_next() -> Result<(), String> {
        let both = [CPT, FO];
        let table = two_people(7)?;
        let mut model = Model::default();
        settle(&table, &mut model, |m| next_actor(m, &both, None).is_some())?;
        // The Briefing: either pilot may act, and the one acting keeps the keyboard.
        assert_eq!(next_actor(&model, &both, None), Some(CPT));
        assert_eq!(next_actor(&model, &both, Some(FO)), Some(FO));
        let captain = table
            .controlled()
            .iter()
            .find(|h| h.seat() == CPT)
            .ok_or("no Captain")?;
        captain.submit(Action::Ready).map_err(|e| e.to_string())?;
        // Once the Captain is ready, only the First Officer has anything to do.
        settle(&table, &mut model, |m| {
            next_actor(m, &both, Some(CPT)) == Some(FO)
        })?;
        let _ = table.leave();
        Ok(())
    }

    #[test]
    fn typed_commands_are_recognised() -> Result<(), String> {
        let table = two_people(8)?;
        brief(&table)?;
        let mut model = Model::default();
        settle(&table, &mut model, |m| m.view_of(CPT).is_some())?;
        let keyboard = Keyboard::spawn();
        let mut run =
            |line: &str| command(&table, line, &mut model, &keyboard).map_err(|e| e.to_string());
        // Choices are not commands.
        assert!(run("3")?.is_none());
        assert!(run("b")?.is_none());
        for line in ["u", "R", "n", "p", "p"] {
            assert!(matches!(run(line)?, Some(Command::Handled)), "{line}");
        }
        assert!(matches!(run("Q")?, Some(Command::Leave(_))));
        Ok(())
    }
}
