//! Terminal front end: menus, setup progress and play as lines of text.

mod play;
pub(crate) mod render;

use std::time::Duration;

use tabletop_menu::cli::{InputClosed, Keyboard, run_menu};
use tabletop_table::ShareInfo;

use crate::menu::{Act, GpMenu, Screen};
use crate::setup::{self, Pending, Table};

const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Run the terminal front end until the user quits.
pub(crate) fn run(
    catalogue: glide_path_rules::Catalogue,
) -> Result<(), Box<dyn std::error::Error>> {
    Ok(run_menus(catalogue)?)
}

fn run_menus(catalogue: glide_path_rules::Catalogue) -> std::io::Result<()> {
    let keyboard = Keyboard::spawn();
    let mut menu = GpMenu::with_catalogue(catalogue);
    loop {
        menu.spec_mut().refresh_saves();
        let Some(action) = run_menu(&mut menu, &keyboard)? else {
            return Ok(());
        };
        let (launch, kind) = match menu.spec_mut().act(action) {
            Act::Start(launch, kind) => (launch, kind),
            Act::Message(message) => {
                menu.set_message(Some(message));
                continue;
            }
            Act::Quit => return Ok(()),
        };
        let early = launch.can_start_early();
        let share = launch.share_info();
        let table = match wait_for_table(&setup::spawn(launch), share, early, &keyboard) {
            Ok(Ok(Some(table))) => table,
            Ok(Ok(None)) => continue,
            Ok(Err(message)) => {
                menu.set_message(Some(message));
                continue;
            }
            Err(InputClosed) => return Ok(()),
        };
        let Some(result) = play::play(&table, &keyboard)? else {
            return Ok(());
        };
        drop(table);
        menu.spec_mut().finish(kind, result);
        menu.show(Screen::AfterGame);
    }
}

/// Show setup progress until the table is ready; pressing Enter cancels.
fn wait_for_table(
    pending: &Pending,
    mut share: Option<ShareInfo>,
    early: bool,
    keyboard: &Keyboard,
) -> Result<Result<Option<Table>, String>, InputClosed> {
    if let Some(share) = &share {
        println!("Tell the other pilot to join at:");
        println!("  Local network: {}", share.local_text());
        println!("  Internet:      {}", share.public_text());
        println!("  Port:          {}", share.port);
        println!("  Note: {}", share.internet_note());
    }
    if early {
        println!("Type 's' to start without the other pilot, or press Enter to cancel.");
    }
    loop {
        if let Some(share) = &mut share
            && share.poll()
        {
            println!("  Internet:      {}", share.public_text());
        }
        while let Some(text) = pending.progress() {
            println!("{text}");
        }
        if let Some(result) = pending.poll() {
            while let Some(text) = pending.progress() {
                println!("{text}");
            }
            return Ok(result);
        }
        match keyboard.line_within(POLL_INTERVAL)? {
            Some(line) if line.is_empty() => {
                pending.cancel();
                println!("Cancelled.");
                return Ok(Ok(None));
            }
            Some(line) if early && line.eq_ignore_ascii_case("s") => {
                pending.start_now();
                println!("Starting; the computer flies for the other pilot until they are back.");
            }
            Some(_) if early => println!(
                "The game has not started yet ('s' starts without the other pilot, Enter \
                 cancels)."
            ),
            Some(_) => println!("The game has not started yet (press Enter to cancel)."),
            None => {}
        }
    }
}
