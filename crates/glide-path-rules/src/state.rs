//! The state the base rules touch, and the station effects.

use rand::RngExt;
use tabletop_core::{Ctx, Events, Visible};

use crate::data::Scenario;
use crate::events::Event;
use crate::flight::{Descent, Route};
use crate::game::GlidePath;
use crate::outcome::{LossReason, RuleError};
use crate::panel::{Panel, focused};
use crate::tuning::Tuning;
use crate::types::{Die, DieId, MAX_FACE, MIN_FACE, Seat, SeatMap, SlotId, StationKind};

/// An immediate loss, or nothing.
pub(crate) type Flow = Result<(), LossReason>;

/// What effects use while changing state: the RNG and game time, and the events produced.
pub(crate) struct Fx<'a, 'b> {
    pub(crate) ctx: &'a mut Ctx<'b>,
    pub(crate) events: Events<GlidePath>,
}

impl<'a, 'b> Fx<'a, 'b> {
    pub(crate) const fn new(ctx: &'a mut Ctx<'b>) -> Self {
        Self {
            ctx,
            events: Vec::new(),
        }
    }

    /// An event everyone sees.
    pub(crate) fn emit(&mut self, event: Event) {
        self.events.push(Visible::public(event));
    }

    /// An event only `seat` sees.
    pub(crate) fn private(&mut self, seat: Seat, event: Event) {
        self.events.push(Visible::private(seat, event));
    }

    /// An event everyone but `seat` sees.
    pub(crate) fn others(&mut self, seat: Seat, event: Event) {
        self.events.push(Visible {
            audience: tabletop_core::Audience::AllExcept(seat),
            event,
        });
    }

    /// Roll a die.
    pub(crate) fn roll(&mut self) -> u8 {
        self.ctx.rng.random_range(MIN_FACE..=MAX_FACE)
    }
}

/// Everything the base rules touch.
#[derive(Debug, Clone)]
pub(crate) struct Core {
    pub(crate) panel: Panel,
    pub(crate) route: Route,
    pub(crate) descent: Descent,
    pub(crate) hands: SeatMap<Vec<Die>>,
    pub(crate) tilt: i8,
    pub(crate) low: u8,
    pub(crate) high: u8,
    pub(crate) brake_rating: u8,
    pub(crate) focus: u8,
    pub(crate) retry: u8,
    pub(crate) retry_supply: u8,
    pub(crate) traffic_supply: u8,
    pub(crate) final_speed: Option<u8>,
    pub(crate) round: u16,
    pub(crate) tuning: Tuning,
}

impl Core {
    /// The state at setup (rules §6).
    pub(crate) fn new(scenario: &Scenario) -> Result<Self, RuleError> {
        let bad = |why: &str| RuleError::BadScenario(why.to_owned());
        if scenario.route.segments.len() < 2 {
            return Err(bad("the route is too short"));
        }
        if scenario.descent.steps.len() < 2 {
            return Err(bad("the descent profile is too short"));
        }
        let tuning = scenario.tuning.clone();
        let placed = u8::try_from(scenario.route.traffic()).map_err(|_| bad("too much traffic"))?;
        let traffic_supply = tuning
            .traffic_tokens
            .checked_sub(placed)
            .ok_or_else(|| bad("more traffic than tokens"))?;
        let mut route = scenario.route.clone();
        route.current = 0;
        let mut descent = scenario.descent.clone();
        descent.current = 0;
        Ok(Self {
            panel: Panel::base(),
            route,
            descent,
            hands: SeatMap::default(),
            tilt: 0,
            low: tuning.start_low,
            high: tuning.start_high,
            brake_rating: 0,
            focus: 0,
            retry: 0,
            retry_supply: tuning.retry_tokens,
            traffic_supply,
            final_speed: None,
            round: 1,
            tuning,
        })
    }

    /// The value `seat`'s die would have on `slot` after `focus`, if the placement is legal.
    pub(crate) fn check_place(
        &self,
        seat: Seat,
        die: DieId,
        slot: SlotId,
        focus: i8,
    ) -> Result<u8, RuleError> {
        let die = self
            .hands
            .get(seat)
            .iter()
            .find(|d| d.id == die)
            .ok_or(RuleError::NoSuchDie(die))?;
        let value = focused(die.value, focus, self.focus)?;
        self.panel.check(seat, value, slot)?;
        Ok(value)
    }

    /// Place `seat`'s die on `slot` and resolve the slot's effect.
    pub(crate) fn place(
        &mut self,
        seat: Seat,
        die: DieId,
        slot: SlotId,
        focus: i8,
        fx: &mut Fx<'_, '_>,
    ) -> Result<Flow, RuleError> {
        let value = self.check_place(seat, die, slot, focus)?;
        self.hands.get_mut(seat).retain(|d| d.id != die);
        self.focus = self.focus.saturating_sub(focus.unsigned_abs());
        let target = self
            .panel
            .slot_mut(slot)
            .ok_or(RuleError::Internal("checked slot vanished"))?;
        target.occupant = Some(crate::panel::Placed { seat, value });
        fx.emit(Event::DiePlaced {
            seat,
            slot,
            value,
            focus,
        });
        Ok(self.resolve(slot, value, fx))
    }

    fn resolve(&mut self, slot: SlotId, value: u8, fx: &mut Fx<'_, '_>) -> Flow {
        match slot.station {
            StationKind::Attitude => self.attitude(fx),
            StationKind::Thrust => self.thrust(fx),
            StationKind::Comms => {
                self.comms(value, fx);
                Ok(())
            }
            StationKind::Gear => {
                if self.deploy(slot, fx) {
                    self.low = self.low.saturating_add(1);
                    fx.emit(Event::DragChanged {
                        low: self.low,
                        high: self.high,
                    });
                }
                Ok(())
            }
            StationKind::Flaps => {
                if self.deploy(slot, fx) {
                    self.high = self.high.saturating_add(1);
                    fx.emit(Event::DragChanged {
                        low: self.low,
                        high: self.high,
                    });
                }
                Ok(())
            }
            StationKind::Brakes => {
                if self.deploy(slot, fx) {
                    self.brake_rating = value;
                    fx.emit(Event::BrakesChanged { rating: value });
                }
                Ok(())
            }
            StationKind::Focus => {
                if self.focus < self.tuning.focus_capacity {
                    self.focus += 1;
                    fx.emit(Event::FocusGained { total: self.focus });
                }
                Ok(())
            }
        }
    }

    /// Turn on `slot`'s light; `false` if it already was on.
    fn deploy(&mut self, slot: SlotId, fx: &mut Fx<'_, '_>) -> bool {
        match self.panel.slot_mut(slot) {
            Some(target) if !target.deployed => {
                target.deployed = true;
                fx.emit(Event::Deployed { slot });
                true
            }
            _ => false,
        }
    }

    /// Attitude, once both dice are placed (rules §3.2).
    fn attitude(&mut self, fx: &mut Fx<'_, '_>) -> Flow {
        let Some((cpt, fo)) = self.panel.pair(StationKind::Attitude) else {
            return Ok(());
        };
        if cpt == fo {
            return Ok(());
        }
        let from = self.tilt;
        // Toward the seat that played the higher die: Captain negative, First Officer positive.
        let change = i16::from(fo) - i16::from(cpt);
        self.tilt = clamp_i8(i16::from(from) + change);
        fx.emit(Event::TiltChanged {
            from,
            to: self.tilt,
        });
        if self.tilt.abs() > self.tuning.max_tilt {
            return Err(LossReason::Stall);
        }
        Ok(())
    }

    /// Thrust, once both dice are placed (rules §3.2).
    fn thrust(&mut self, fx: &mut Fx<'_, '_>) -> Flow {
        let Some((cpt, fo)) = self.panel.pair(StationKind::Thrust) else {
            return Ok(());
        };
        let speed = cpt.saturating_add(fo);
        if self.descent.is_final() {
            self.final_speed = Some(speed);
            fx.emit(Event::FinalSpeed { speed });
            return Ok(());
        }
        let advance = speed_to_advance(speed, self.low, self.high);
        fx.emit(Event::SpeedResolved { speed, advance });
        self.advance(advance, fx)
    }

    /// Fly `steps` segments, checking each segment as it is left (rules §5.2).
    pub(crate) fn advance(&mut self, steps: u8, fx: &mut Fx<'_, '_>) -> Flow {
        for _ in 0..steps {
            let from = self.route.current;
            let leaving = self.route.here().ok_or(LossReason::Overshoot)?;
            if leaving
                .heading
                .as_ref()
                .is_some_and(|heading| !heading.contains(&self.tilt))
            {
                return Err(LossReason::OffCourse);
            }
            if self.route.at_runway() {
                return Err(LossReason::Overshoot);
            }
            if leaving.traffic > 0 {
                return Err(LossReason::Collision);
            }
            self.route.current = from + 1;
            fx.emit(Event::Advanced {
                from,
                to: self.route.current,
            });
        }
        Ok(())
    }

    /// Comms: clear one traffic token `value - 1` segments ahead.
    fn comms(&mut self, value: u8, fx: &mut Fx<'_, '_>) {
        let target = self.route.current + usize::from(value.saturating_sub(1));
        if let Some(segment) = self.route.segments.get_mut(target)
            && segment.traffic > 0
        {
            segment.traffic -= 1;
            self.traffic_supply = self.traffic_supply.saturating_add(1);
            fx.emit(Event::TrafficCleared { segment: target });
        }
    }
}

/// Segments a speed advances the plane, given the drag thresholds (rules §3.2).
#[must_use]
pub const fn speed_to_advance(speed: u8, low: u8, high: u8) -> u8 {
    if speed < low {
        0
    } else if speed <= high {
        1
    } else {
        2
    }
}

fn clamp_i8(value: i16) -> i8 {
    i8::try_from(value).unwrap_or(if value < 0 { i8::MIN } else { i8::MAX })
}

#[cfg(test)]
pub(crate) mod testing {
    //! Building states with chosen dice.

    use rand::SeedableRng;
    use tabletop_core::{Ctx, GameRng};

    use super::Core;
    use crate::data::{Scenario, Tier};
    use crate::flight::{AltitudeStep, Descent, Route, Segment};
    use crate::tuning::Tuning;
    use crate::types::{Die, DieId, Seat};

    /// A segment with `traffic` tokens.
    pub(crate) fn segment(traffic: u8) -> Segment {
        Segment {
            traffic,
            traffic_dice: 0,
            heading: None,
        }
    }

    /// A scenario with these segments and `steps` descent steps (Captain first in each).
    pub(crate) fn scenario(segments: Vec<Segment>, steps: usize) -> Scenario {
        Scenario {
            id: "T".to_owned(),
            name: "Test".to_owned(),
            tier: Tier::Routine,
            route: Route {
                id: "T".to_owned(),
                name: "Test".to_owned(),
                segments,
                current: 0,
            },
            descent: Descent {
                id: "T".to_owned(),
                name: "Test".to_owned(),
                steps: (0..steps)
                    .map(|_| AltitudeStep {
                        altitude: 0,
                        first: Seat::Captain,
                        retry: false,
                    })
                    .collect(),
                current: 0,
            },
            tuning: Tuning::default(),
        }
    }

    /// The state for `scenario`, with no traffic outside the route.
    pub(crate) fn core(segments: Vec<Segment>, steps: usize) -> Core {
        Core::new(&scenario(segments, steps)).unwrap_or_else(|_| unreachable_core())
    }

    #[expect(clippy::panic, reason = "test helper: the test scenario is valid")]
    fn unreachable_core() -> Core {
        panic!("test scenario rejected")
    }

    /// Give `seat` dice with these values (ids from 0).
    pub(crate) fn hand(core: &mut Core, seat: Seat, values: &[u8]) {
        *core.hands.get_mut(seat) = values
            .iter()
            .zip(0..)
            .map(|(&value, id)| Die {
                id: DieId(id),
                value,
            })
            .collect();
    }

    /// A fixed RNG for effects.
    pub(crate) fn rng() -> GameRng {
        GameRng::seed_from_u64(7)
    }

    /// A context at time zero.
    pub(crate) fn ctx(rng: &mut GameRng) -> Ctx<'_> {
        Ctx {
            rng,
            now: std::time::Duration::ZERO,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{core, ctx, hand, rng, segment};
    use super::*;
    use crate::types::StationKind::{Attitude, Brakes, Comms, Flaps, Focus, Gear, Thrust};

    const CPT: Seat = Seat::Captain;
    const FO: Seat = Seat::FirstOfficer;

    fn id(station: StationKind, index: u8) -> SlotId {
        SlotId::new(station, index)
    }

    /// Place die `die` of `seat` and return the flow.
    fn place(core: &mut Core, seat: Seat, die: u8, slot: SlotId) -> Result<Flow, RuleError> {
        let mut rng = rng();
        let mut ctx = ctx(&mut rng);
        let mut fx = Fx::new(&mut ctx);
        core.place(seat, DieId(die), slot, 0, &mut fx)
    }

    #[test]
    fn attitude_tilts_toward_the_higher_die() -> Result<(), RuleError> {
        let mut core = core(vec![segment(0), segment(0)], 3);
        hand(&mut core, CPT, &[2]);
        hand(&mut core, FO, &[3]);
        assert_eq!(place(&mut core, CPT, 0, id(Attitude, 0))?, Ok(()));
        assert_eq!(core.tilt, 0);
        assert_eq!(place(&mut core, FO, 0, id(Attitude, 1))?, Ok(()));
        assert_eq!(core.tilt, 1);
        Ok(())
    }

    #[test]
    fn too_much_tilt_stalls() -> Result<(), RuleError> {
        let mut core = core(vec![segment(0), segment(0)], 3);
        hand(&mut core, CPT, &[6]);
        hand(&mut core, FO, &[3]);
        place(&mut core, FO, 0, id(Attitude, 1))?.ok();
        assert_eq!(
            place(&mut core, CPT, 0, id(Attitude, 0))?,
            Err(LossReason::Stall)
        );
        assert_eq!(core.tilt, -3);
        Ok(())
    }

    #[test]
    fn speed_turns_into_advance() {
        assert_eq!(speed_to_advance(4, 5, 8), 0);
        assert_eq!(speed_to_advance(5, 5, 8), 1);
        assert_eq!(speed_to_advance(8, 5, 8), 1);
        assert_eq!(speed_to_advance(9, 5, 8), 2);
    }

    #[test]
    fn thrust_advances_and_checks_each_segment() -> Result<(), RuleError> {
        let mut clear = core(vec![segment(0), segment(0), segment(1)], 3);
        hand(&mut clear, CPT, &[5]);
        hand(&mut clear, FO, &[5]);
        place(&mut clear, CPT, 0, id(Thrust, 0))?.ok();
        // 10 > high 8: two segments; entering traffic is fine.
        assert_eq!(place(&mut clear, FO, 0, id(Thrust, 1))?, Ok(()));
        assert_eq!(clear.route.current, 2);

        let mut busy = core(vec![segment(0), segment(1), segment(0)], 3);
        hand(&mut busy, CPT, &[5]);
        hand(&mut busy, FO, &[5]);
        place(&mut busy, CPT, 0, id(Thrust, 0))?.ok();
        assert_eq!(
            place(&mut busy, FO, 0, id(Thrust, 1))?,
            Err(LossReason::Collision)
        );
        Ok(())
    }

    #[test]
    fn slow_thrust_stays_put() -> Result<(), RuleError> {
        let mut slow = core(vec![segment(1), segment(0)], 3);
        hand(&mut slow, CPT, &[1]);
        hand(&mut slow, FO, &[2]);
        place(&mut slow, CPT, 0, id(Thrust, 0))?.ok();
        // Speed 3 < low 5: no advance, so no collision check.
        assert_eq!(place(&mut slow, FO, 0, id(Thrust, 1))?, Ok(()));
        assert_eq!(slow.route.current, 0);
        Ok(())
    }

    #[test]
    fn leaving_the_runway_overshoots() -> Result<(), RuleError> {
        let mut core = core(vec![segment(0), segment(0)], 3);
        core.route.current = 1;
        hand(&mut core, CPT, &[3]);
        hand(&mut core, FO, &[3]);
        place(&mut core, CPT, 0, id(Thrust, 0))?.ok();
        assert_eq!(
            place(&mut core, FO, 0, id(Thrust, 1))?,
            Err(LossReason::Overshoot)
        );
        Ok(())
    }

    #[test]
    fn heading_windows_are_checked_when_leaving() -> Result<(), RuleError> {
        let mut windy = segment(0);
        windy.heading = Some(vec![1, 2]);
        let mut core = core(vec![windy, segment(0)], 3);
        hand(&mut core, CPT, &[3]);
        hand(&mut core, FO, &[3]);
        place(&mut core, CPT, 0, id(Thrust, 0))?.ok();
        assert_eq!(
            place(&mut core, FO, 0, id(Thrust, 1))?,
            Err(LossReason::OffCourse)
        );
        Ok(())
    }

    #[test]
    fn final_round_thrust_records_the_speed() -> Result<(), RuleError> {
        let mut core = core(vec![segment(0), segment(0)], 2);
        core.descent.current = 1;
        hand(&mut core, CPT, &[3]);
        hand(&mut core, FO, &[4]);
        place(&mut core, CPT, 0, id(Thrust, 0))?.ok();
        assert_eq!(place(&mut core, FO, 0, id(Thrust, 1))?, Ok(()));
        assert_eq!((core.final_speed, core.route.current), (Some(7), 0));
        Ok(())
    }

    #[test]
    fn comms_clears_traffic_ahead() -> Result<(), RuleError> {
        let mut core = core(vec![segment(0), segment(0), segment(2)], 3);
        let supply = core.traffic_supply;
        hand(&mut core, FO, &[3, 6]);
        place(&mut core, FO, 0, id(Comms, 1))?.ok();
        assert_eq!(core.route.segments.get(2).map(|s| s.traffic), Some(1));
        assert_eq!(core.traffic_supply, supply + 1);
        // Beyond the runway: no effect.
        place(&mut core, FO, 1, id(Comms, 2))?.ok();
        assert_eq!(core.route.traffic(), 1);
        Ok(())
    }

    #[test]
    fn gear_flaps_and_brakes_deploy_once() -> Result<(), RuleError> {
        let mut core = core(vec![segment(0), segment(0)], 3);
        hand(&mut core, CPT, &[1, 2, 4]);
        hand(&mut core, FO, &[1]);
        place(&mut core, CPT, 0, id(Gear, 0))?.ok();
        place(&mut core, FO, 0, id(Flaps, 0))?.ok();
        place(&mut core, CPT, 1, id(Brakes, 0))?.ok();
        assert_eq!((core.low, core.high, core.brake_rating), (6, 9, 2));
        core.panel.clear();
        // A die on a deployed slot is legal but does nothing.
        place(&mut core, CPT, 2, id(Brakes, 1))?.ok();
        assert_eq!(core.brake_rating, 4);
        hand(&mut core, CPT, &[2]);
        place(&mut core, CPT, 0, id(Gear, 0))?.ok();
        assert_eq!(core.low, 6);
        Ok(())
    }

    #[test]
    fn focus_is_gained_up_to_capacity_and_spent() -> Result<(), RuleError> {
        let mut core = core(vec![segment(0), segment(0)], 3);
        hand(&mut core, FO, &[1, 1, 1, 4]);
        for (die, index) in [(0, 0), (1, 1), (2, 2)] {
            place(&mut core, FO, die, id(Focus, index))?.ok();
        }
        assert_eq!(core.focus, 3);
        core.panel.clear();
        hand(&mut core, FO, &[1, 1, 1, 4]);
        place(&mut core, FO, 0, id(Focus, 0))?.ok();
        assert_eq!(core.focus, 3);
        // A 4 spent up to a 6 for Flaps 4? Flaps 4 needs order; Comms takes anything.
        let mut rng = rng();
        let mut ctx = ctx(&mut rng);
        let mut fx = Fx::new(&mut ctx);
        assert_eq!(core.check_place(FO, DieId(3), id(Comms, 1), 2), Ok(6));
        core.place(FO, DieId(3), id(Comms, 1), -2, &mut fx)?.ok();
        assert_eq!(core.focus, 1);
        assert_eq!(
            core.check_place(FO, DieId(3), id(Comms, 2), 0),
            Err(RuleError::NoSuchDie(DieId(3)))
        );
        Ok(())
    }
}
