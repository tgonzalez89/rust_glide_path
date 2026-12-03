//! What the Steady pilot values, and the tuned sets it uses depending on the active modules.

use glide_path_rules::Modules;

/// The scores the Steady pilot gives things. Larger is more important.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Weights {
    /// Placing on a control before other slots: the partner then knows what to match.
    pub controls_first: i32,
    /// Opening an icy rung (the first die of the pair) while the partner still holds many dice.
    pub rung_first: i32,
    /// Budget pressure (percent) below which duties and extras score as they are.
    pub free_pressure: i32,
    /// How strongly pressure above that favours duties over extras (percent).
    pub pressure_scale: i32,
    /// A landing condition that would fail: the plane not level, too fast for the brakes.
    pub rough_landing: i32,
    /// A light or a traffic token the final round still needs.
    pub last_chance: i32,
    /// Clearing a traffic token, before how near it is.
    pub clear_traffic: i32,
    /// Clearing traffic in the plane's segment, which holds it back.
    pub blocking_traffic: i32,
    /// An icy rung, whatever is left of the ladder.
    pub rung_base: i32,
    /// An icy rung, per rung left per round to go.
    pub rung_urgency: i32,
    /// Feeding a tank that would not last the remaining rounds otherwise.
    pub fuel_critical: i32,
    /// A unit of fuel saved while the tank is tight.
    pub fuel_tight: i32,
    /// A unit of fuel saved while the tank is comfortable.
    pub fuel_loose: i32,
    /// A Focus token while the crew holds none.
    pub focus: i32,
    /// How much less each Focus token already held makes the next one worth.
    pub focus_drop: i32,
    /// A gear light, before urgency.
    pub gear: i32,
    /// A flap light, before urgency.
    pub flaps: i32,
    /// Lights still off, per light per round to go.
    pub light_urgency: i32,
    /// A flap raising the high drag threshold while double moves are still needed.
    pub drag_flaps: i32,
    /// A gear light raising the low drag threshold while the plane still has far to go.
    pub drag_gear: i32,
    /// Each segment behind the pace needed to reach the runway.
    pub behind: i32,
    /// Each segment ahead of that pace.
    pub ahead: i32,
    /// A double move while the route still needs double moves.
    pub double_now: i32,
    /// Each point of tilt outside the final round.
    pub tilt: i32,
    /// Leaving a segment outside its heading window.
    pub heading_miss: i32,
}

impl Default for Weights {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl Weights {
    /// For scenarios without special modules (tuned on S01, S02, S04, S05, S06, S10, S12).
    pub const DEFAULT: Self = Self {
        controls_first: 25,
        rung_first: 0,
        free_pressure: 22,
        pressure_scale: 200,
        rough_landing: 400,
        last_chance: 75,
        clear_traffic: 45,
        blocking_traffic: 90,
        rung_base: 60,
        rung_urgency: 200,
        fuel_critical: 150,
        fuel_tight: 9,
        fuel_loose: 4,
        focus: 8,
        focus_drop: 2,
        gear: 40,
        flaps: 15,
        light_urgency: 25,
        drag_flaps: 24,
        drag_gear: 8,
        behind: 43,
        ahead: 10,
        double_now: 37,
        tilt: 15,
        heading_miss: 120,
    };

    /// For an Icy Runway (tuned on S08, S11, S14).
    pub const ICY: Self = Self {
        controls_first: 50,
        rung_first: 50,
        free_pressure: 11,
        pressure_scale: 200,
        rough_landing: 500,
        last_chance: 112,
        clear_traffic: 45,
        blocking_traffic: 67,
        rung_base: 60,
        rung_urgency: 200,
        fuel_critical: 150,
        fuel_tight: 9,
        fuel_loose: 4,
        focus: 20,
        focus_drop: 2,
        gear: 40,
        flaps: 27,
        light_urgency: 31,
        drag_flaps: 15,
        drag_gear: 10,
        behind: 39,
        ahead: 15,
        double_now: 37,
        tilt: 8,
        heading_miss: 150,
    };

    /// For a tight budget of fuel or rounds: Fuel, Fuel Leak, Late Clearance (tuned on S03, S07,
    /// S09, S13).
    pub const FUEL: Self = Self {
        controls_first: 30,
        rung_first: 0,
        free_pressure: 7,
        pressure_scale: 200,
        rough_landing: 500,
        last_chance: 600,
        clear_traffic: 75,
        blocking_traffic: 150,
        rung_base: 60,
        rung_urgency: 200,
        fuel_critical: 84,
        fuel_tight: 13,
        fuel_loose: 1,
        focus: 10,
        focus_drop: 3,
        gear: 20,
        flaps: 11,
        light_urgency: 50,
        drag_flaps: 18,
        drag_gear: 10,
        behind: 35,
        ahead: 20,
        double_now: 75,
        tilt: 15,
        heading_miss: 45,
    };

    /// The set for these modules: Icy Runway first, then fuel and Late Clearance.
    #[must_use]
    pub const fn for_modules(modules: &Modules) -> Self {
        if modules.icy.is_some() {
            Self::ICY
        } else if modules.fuel.is_some() || modules.late_clearance {
            Self::FUEL
        } else {
            Self::DEFAULT
        }
    }

    /// Every weight by name, for tuning.
    pub fn named_mut(&mut self) -> [(&'static str, &mut i32); 25] {
        [
            ("controls_first", &mut self.controls_first),
            ("rung_first", &mut self.rung_first),
            ("free_pressure", &mut self.free_pressure),
            ("pressure_scale", &mut self.pressure_scale),
            ("rough_landing", &mut self.rough_landing),
            ("last_chance", &mut self.last_chance),
            ("clear_traffic", &mut self.clear_traffic),
            ("blocking_traffic", &mut self.blocking_traffic),
            ("rung_base", &mut self.rung_base),
            ("rung_urgency", &mut self.rung_urgency),
            ("fuel_critical", &mut self.fuel_critical),
            ("fuel_tight", &mut self.fuel_tight),
            ("fuel_loose", &mut self.fuel_loose),
            ("focus", &mut self.focus),
            ("focus_drop", &mut self.focus_drop),
            ("gear", &mut self.gear),
            ("flaps", &mut self.flaps),
            ("light_urgency", &mut self.light_urgency),
            ("drag_flaps", &mut self.drag_flaps),
            ("drag_gear", &mut self.drag_gear),
            ("behind", &mut self.behind),
            ("ahead", &mut self.ahead),
            ("double_now", &mut self.double_now),
            ("tilt", &mut self.tilt),
            ("heading_miss", &mut self.heading_miss),
        ]
    }
}

#[cfg(test)]
mod tests {
    use glide_path_rules::{Fuel, Icy};

    use super::*;

    #[test]
    fn the_set_follows_the_modules() {
        let mut modules = Modules::default();
        assert_eq!(Weights::for_modules(&modules), Weights::DEFAULT);
        modules.late_clearance = true;
        assert_eq!(Weights::for_modules(&modules), Weights::FUEL);
        modules.late_clearance = false;
        modules.fuel = Some(Fuel {
            level: 20,
            leak: false,
            fed: false,
        });
        assert_eq!(Weights::for_modules(&modules), Weights::FUEL);
        // An icy runway wins over fuel.
        modules.icy = Some(Icy {
            rungs: vec![2, 3, 4, 5],
            completed: 0,
            final_rating: 6,
        });
        assert_eq!(Weights::for_modules(&modules), Weights::ICY);
        let mut weights = Weights::DEFAULT;
        for (_, value) in weights.named_mut() {
            *value += 1;
        }
        assert_eq!(weights.tilt, Weights::DEFAULT.tilt + 1);
    }
}
