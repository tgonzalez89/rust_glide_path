//! The end of a flight: how it ended, why, and where the plane was.

use glide_path_rules::{CockpitView, Outcome, Phase};

/// What the win or loss card shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Debrief {
    pub(crate) won: bool,
    /// "Landed safely", "Lost", "Rough landing".
    pub(crate) title: String,
    /// Why it ended that way, one line each.
    pub(crate) reasons: Vec<String>,
    /// Where the flight stood: round, altitude, distance, tilt, speed, fuel.
    pub(crate) facts: Vec<String>,
}

/// The debrief of a finished flight (`None` while it goes on).
pub(crate) fn debrief(view: &CockpitView) -> Option<Debrief> {
    let Phase::Finished(outcome) = &view.phase else {
        return None;
    };
    let (title, reasons) = match outcome {
        Outcome::Landed => (
            "Landed safely",
            vec!["Every landing check passed.".to_owned()],
        ),
        Outcome::Lost(reason) => ("Lost", vec![capitalised(&reason.to_string())]),
        Outcome::RoughLanding(failures) => (
            "Rough landing",
            failures
                .iter()
                .map(|f| capitalised(&f.to_string()))
                .collect(),
        ),
    };
    let route = &view.route;
    let distance = match route.runway().saturating_sub(route.current) {
        0 => "On the runway".to_owned(),
        1 => "1 segment from the runway".to_owned(),
        n => format!("{n} segments from the runway"),
    };
    let altitude = view.descent.step().map_or(0, |s| s.altitude);
    let mut facts = vec![
        format!(
            "Round {} of {}, {altitude} ft",
            view.round,
            view.descent.steps.len()
        ),
        distance,
        format!("Tilt {:+}", view.tilt),
    ];
    if let Some(speed) = view.final_speed {
        facts.push(format!(
            "Speed {speed} against brakes {}",
            view.brake_rating
        ));
    }
    if let Some(fuel) = &view.modules.fuel {
        facts.push(format!("Fuel {}", fuel.level_label()));
    }
    Some(Debrief {
        won: outcome.is_win(),
        title: title.to_owned(),
        reasons,
        facts,
    })
}

/// `text` with a capital first letter.
fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

#[cfg(test)]
mod tests {
    use glide_path_rules::{Catalogue, GlidePath, LossReason, Seat, WinFailure};
    use tabletop_core::Engine;

    use super::*;

    fn view() -> Result<CockpitView, String> {
        let catalogue =
            Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
                .map_err(|e| e.to_string())?;
        let scenario = catalogue.scenario("S00").map_err(|e| e.to_string())?;
        let (engine, _) = Engine::<GlidePath>::new(scenario, 1).map_err(|e| e.to_string())?;
        Ok(engine.view(Seat::Captain))
    }

    #[test]
    fn a_flight_in_progress_has_no_debrief() -> Result<(), String> {
        assert_eq!(debrief(&view()?), None);
        Ok(())
    }

    #[test]
    fn a_loss_names_the_reason_and_where_it_happened() -> Result<(), String> {
        let mut view = view()?;
        view.phase = Phase::Finished(Outcome::Lost(LossReason::Collision));
        let debrief = debrief(&view).ok_or("no debrief")?;
        assert!(!debrief.won);
        assert_eq!(debrief.title, "Lost");
        assert_eq!(debrief.reasons.len(), 1);
        assert!(
            debrief.facts.iter().any(|f| f.starts_with("Round 1 of")),
            "{:?}",
            debrief.facts
        );
        assert!(debrief.facts.iter().any(|f| f.contains("from the runway")));
        Ok(())
    }

    #[test]
    fn a_rough_landing_lists_each_failure() -> Result<(), String> {
        let mut view = view()?;
        view.route.current = view.route.runway();
        view.final_speed = Some(9);
        view.phase = Phase::Finished(Outcome::RoughLanding(vec![
            WinFailure::GearNotDown,
            WinFailure::TooFast {
                speed: 9,
                brakes: 4,
            },
        ]));
        let debrief = debrief(&view).ok_or("no debrief")?;
        assert_eq!(debrief.title, "Rough landing");
        assert_eq!(debrief.reasons.len(), 2);
        assert!(debrief.facts.contains(&"On the runway".to_owned()));
        assert!(debrief.facts.iter().any(|f| f.starts_with("Speed 9")));
        Ok(())
    }

    #[test]
    fn a_landing_is_a_win() -> Result<(), String> {
        let mut view = view()?;
        view.phase = Phase::Finished(Outcome::Landed);
        let debrief = debrief(&view).ok_or("no debrief")?;
        assert!(debrief.won);
        assert_eq!(debrief.title, "Landed safely");
        Ok(())
    }
}
