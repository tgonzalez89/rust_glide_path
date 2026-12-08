//! The game screen: narrate events, show the cockpit and the choices of whoever acts.
//!
//! With both seats at this computer (hot-seat), the screen asks to pass the keyboard before
//! showing the other pilot's dice, and private events are not narrated.

use std::time::Duration;

use glide_path_rules::{Action, CockpitView, GlidePath, Seat, Step};
use tabletop_core::choice::{Choice, Picked};
use tabletop_menu::cli::{InputClosed, Keyboard, prompt};
use tabletop_session::Ask;
use tabletop_table::{LEFT_GAME, Model};

use super::render;
use crate::flight::{Crew, Flight, Line};
use crate::setup::Table;

const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Play until the game ends or the player leaves. Returns the result text, or `None` if input
/// ended.
pub(crate) fn play(table: &Table, keyboard: &Keyboard) -> std::io::Result<Option<String>> {
    let mut flight = Flight::new(table);
    intro(table, flight.crew());
    let mut prompted = 0;
    let mut warned = false;
    let mut cautioned = false;
    let mut acting = None;

    loop {
        if narrate(table, &mut flight) {
            prompted = 0;
        }
        if let Some(result) = flight.result(table) {
            println!(
                "
{result}"
            );
            return Ok(Some(result));
        }
        if let Some(seat) = flight.advance() {
            if !pass_to(table, seat, flight.model().is_paused(), keyboard)? {
                return Ok(None);
            }
            flight.handed_over(seat);
        }
        if flight.acting() != acting {
            acting = flight.acting();
            prompted = 0;
        }
        caution(&flight, &mut cautioned)?;
        let model = flight.model();
        let choices = flight.choices();
        if let Some(view) = flight.view()
            && !choices.is_empty()
            && !model.is_paused()
        {
            let left = model.time_left().map(|left| left.as_secs());
            if prompted != model.seq() {
                show(view, &choices, flight.steps());
                let time = left.map_or_else(String::new, |s| format!(" ({s} s left)"));
                prompt(&format!("{}, your choice{time}: ", view.me))?;
                prompted = model.seq();
                warned = false;
            } else if !warned && left.is_some_and(|s| s < 5) {
                println!(
                    "
  ! Hurry: less than 5 seconds left."
                );
                prompt("Your choice: ")?;
                warned = true;
            }
        }

        let line = match keyboard.line_within(POLL_INTERVAL) {
            Ok(Some(line)) => line,
            Ok(None) => continue,
            Err(InputClosed) => return Ok(None),
        };
        if flight.warning().is_some() {
            prompted = 0;
            if answer_warning(table, &mut flight, &line) {
                continue;
            }
        }
        match command(table, &line, flight.model_mut(), keyboard)? {
            Some(Command::Leave(result)) => return Ok(Some(result)),
            Some(Command::Closed) => return Ok(None),
            Some(Command::Handled) => {
                prompted = 0;
                continue;
            }
            None => {}
        }
        if flight.model().is_paused() {
            println!("  The game is paused ('p' goes on).");
            continue;
        }
        if line.eq_ignore_ascii_case("c") && flight.switch_actor() {
            prompted = 0;
            continue;
        }
        if line.eq_ignore_ascii_case("b") {
            if flight.back() {
                prompted = 0;
            } else {
                println!("  Nothing to go back to.");
            }
            continue;
        }
        pick_choice(table, &mut flight, &line, choices.len(), &mut prompted);
    }
}

fn pick_choice(table: &Table, flight: &mut Flight, line: &str, count: usize, prompted: &mut u64) {
    let picked = line
        .parse::<usize>()
        .ok()
        .and_then(|n| n.checked_sub(1))
        .and_then(|index| flight.pick(index));
    match picked {
        Some(Picked::Action(action)) => flight.submit(table, action),
        Some(Picked::Deeper) => *prompted = 0,
        None if count == 0 => println!("  Nothing to do right now. ('q' leaves the game)"),
        None => {
            println!("  Type a number from 1 to {count}.");
            *prompted = 0;
        }
    }
}

/// Say once why the action just chosen is held back.
fn caution(flight: &Flight, cautioned: &mut bool) -> std::io::Result<()> {
    match flight.warning() {
        Some(danger) if !*cautioned => {
            println!("\n  ! Careful: {danger}.");
            prompt("  Type 'y' to do it anyway; anything else goes back: ")?;
            *cautioned = true;
        }
        Some(_) => {}
        None => *cautioned = false,
    }
    Ok(())
}

/// The answer to a warning: 'y' submits the held-back action, anything else drops it.
/// `true` if `line` is used up (otherwise it is read as usual, e.g. a command).
fn answer_warning(table: &Table, flight: &mut Flight, line: &str) -> bool {
    let line = line.trim();
    if line.eq_ignore_ascii_case("y") {
        if let Some(action) = flight.confirm() {
            flight.submit(table, action);
        }
        return true;
    }
    flight.back();
    !is_command_during_warning(line)
}

fn is_command_during_warning(line: &str) -> bool {
    line.eq_ignore_ascii_case("q")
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

fn intro(table: &Table, crew: &Crew) {
    match crew.seats.as_slice() {
        [] => println!("\nThe computer pilots fly; you watch. 'q' leaves the game."),
        [seat] => println!(
            "\nYou are {seat}. Type the number of a choice; 'b' goes back a step, 'q' leaves \
             the game."
        ),
        _ => println!(
            "\nBoth pilots are at this computer. Type the number of a choice; 'b' goes back a \
             step, 'c' switches pilots, 'q' leaves the game."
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

/// Apply every pending update, printing the narration. `true` if anything was printed
/// that should be followed by the prompt again.
fn narrate(table: &Table, flight: &mut Flight) -> bool {
    let mut reprompt = false;
    for line in flight.poll(table) {
        match line {
            Line::Event(text) => println!("  {text}"),
            Line::Rejected(error) => {
                println!("  ! {error}");
                reprompt = true;
            }
            Line::Notice(text) => {
                println!("  * {text}");
                reprompt = true;
            }
            Line::Request(text) => {
                println!("  * {text} Type 'y' to agree or 'n' to refuse.");
                reprompt = true;
            }
        }
    }
    reprompt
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
    use super::*;
    use crate::setup::tests::{brief, settle, two_people};

    const CPT: Seat = Seat::Captain;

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

    #[test]
    fn only_quit_falls_through_from_a_warning_prompt() {
        assert!(
            ["", "b", "n", "anything"]
                .iter()
                .all(|line| { !is_command_during_warning(line) })
        );
        assert!(is_command_during_warning("q"));
    }
}
