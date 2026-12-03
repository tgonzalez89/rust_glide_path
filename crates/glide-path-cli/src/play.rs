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

use crate::render;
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
                if !pass_to(seat, keyboard)? {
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

/// Hot-seat: ask to hand the keyboard to `seat` before showing their dice. `false` if input
/// ended.
fn pass_to(seat: Seat, keyboard: &Keyboard) -> std::io::Result<bool> {
    prompt(&format!(
        "\n--- Pass to {seat}. Press Enter when only {seat} is looking. ---"
    ))?;
    Ok(keyboard.line().is_some())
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

/// Whether to narrate `event`: dice values only show on the cockpit in hot-seat games (the
/// other pilot may be looking), and the game's end is announced separately.
fn shown(event: &Event, crew: &Crew) -> bool {
    match event {
        Event::DiceRolled { .. } | Event::Rerolled { .. } => !crew.hot_seat(),
        Event::GameOver(_) => false,
        _ => true,
    }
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
