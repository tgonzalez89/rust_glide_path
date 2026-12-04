//! Whole games between computer pilots, and running many of them at once: for tests and the
//! AI evaluation tools.

use std::any::Any;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use glide_path_rules::{GlidePath, Scenario, SeatMap};
use tabletop_core::{Engine, Status};
use tabletop_session::{SeatStatus, Strategy};

/// More actions than any game takes: a game still going after this many is stuck.
const MAX_ACTIONS: usize = 3000;

/// Play `scenario` from `seed` with these pilots until the game ends, game time standing still
/// (so the Timer never runs out). Returns the finished engine.
///
/// # Errors
///
/// Returns what went wrong: the engine refused the scenario or an action, a pilot found no
/// action, or the game did not end.
pub fn play<S: Strategy<GlidePath>>(
    scenario: &Scenario,
    seed: u64,
    pilots: &mut SeatMap<S>,
) -> Result<Engine<GlidePath>, String> {
    let (mut engine, _) =
        Engine::<GlidePath>::new(scenario.clone(), seed).map_err(|e| e.to_string())?;
    for _ in 0..MAX_ACTIONS {
        let Status::Awaiting(seats) = engine.status() else {
            return Ok(engine);
        };
        let seat = *seats.first().ok_or("nobody is awaited")?;
        let status = SeatStatus::new(seat, engine.status(), engine.deadline());
        let action = pilots
            .get_mut(seat)
            .choose(&engine.view(seat), &status)
            .ok_or_else(|| format!("{seat} found no action"))?;
        engine
            .submit(seat, action, Duration::ZERO)
            .map_err(|e| format!("{seat}: {e}"))?;
    }
    Err(format!("the game did not end in {MAX_ACTIONS} actions"))
}

/// `work` on every job, spread over the machine's cores; results in job order. Each worker
/// takes the next job when it is free, so slow jobs don't hold up the others.
///
/// # Errors
///
/// Returns the panic message if `work` panicked.
pub fn in_parallel<J, R, F>(jobs: &[J], work: F) -> Result<Vec<R>, String>
where
    J: Sync,
    R: Send,
    F: Fn(&J) -> R + Sync,
{
    let next = AtomicUsize::new(0);
    let workers = thread::available_parallelism()
        .map_or(4, usize::from)
        .clamp(1, jobs.len().max(1));
    let (next, work) = (&next, &work);
    thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(move || {
                    let mut done = Vec::new();
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(job) = jobs.get(index) else {
                            break done;
                        };
                        done.push((index, work(job)));
                    }
                })
            })
            .collect();
        // Join every worker before reporting, so a second panic can't escape the scope.
        let joined: Vec<_> = handles
            .into_iter()
            .map(thread::ScopedJoinHandle::join)
            .collect();
        let mut results = Vec::with_capacity(jobs.len());
        for done in joined {
            results.extend(done.map_err(|panic| panic_text(&*panic))?);
        }
        results.sort_unstable_by_key(|(index, _)| *index);
        Ok(results.into_iter().map(|(_, result)| result).collect())
    })
}

/// A panic's message.
fn panic_text(panic: &(dyn Any + Send)) -> String {
    let text = panic
        .downcast_ref::<&str>()
        .map(ToString::to_string)
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "no message".to_owned());
    format!("a worker panicked: {text}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_come_back_in_job_order() -> Result<(), String> {
        let jobs: Vec<u64> = (0..500).collect();
        let squares = in_parallel(&jobs, |n| n * n)?;
        assert_eq!(squares, jobs.iter().map(|n| n * n).collect::<Vec<_>>());
        assert_eq!(in_parallel(&[] as &[u64], |n| *n)?, Vec::<u64>::new());
        Ok(())
    }

    #[test]
    fn a_worker_panic_is_reported() {
        let jobs: Vec<u64> = (0..50).collect();
        let result = in_parallel(&jobs, |n| {
            assert_ne!(*n, 17, "job 17 broke");
            *n
        });
        assert_eq!(
            result,
            Err(
                "a worker panicked: assertion `left != right` failed: job 17 broke
  left: 17
 right: 17"
                    .to_owned()
            )
        );
    }
}
