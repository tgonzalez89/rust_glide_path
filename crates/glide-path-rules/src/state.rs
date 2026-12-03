//! The state the rules touch, and the station effects.

use std::time::Duration;

use rand::RngExt;
use tabletop_core::{Ctx, Events, Visible};

use crate::abilities::{Abilities, AbilityId};
use crate::data::Scenario;
use crate::events::Event;
use crate::flight::{Descent, Route};
use crate::game::GlidePath;
use crate::modules::{FaultId, Modules, Source, Trainee};
use crate::outcome::{LossReason, RuleError};
use crate::panel::{Panel, Placed, Slot, focused};
use crate::tuning::Tuning;
use crate::types::{
    Die, DieId, MAX_FACE, MIN_FACE, Seat, SeatMap, SeatRule, SlotId, StationKind, ValueSet,
};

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

/// Everything the rules touch, except the phase.
#[derive(Debug, Clone)]
pub(crate) struct Core {
    pub(crate) panel: Panel,
    pub(crate) route: Route,
    pub(crate) descent: Descent,
    pub(crate) hands: SeatMap<Vec<Die>>,
    /// Dice still to come from the reserve this round (Low Visibility).
    pub(crate) reserve: SeatMap<u8>,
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
    pub(crate) modules: Modules,
    pub(crate) abilities: Abilities,
    /// Game time when this round's placement began (Timer).
    pub(crate) placement_started: Duration,
    pub(crate) tuning: Tuning,
}

impl Core {
    /// The state at setup (rules §6), before the modules' random setup.
    pub(crate) fn new(scenario: &Scenario) -> Result<Self, RuleError> {
        let bad = |why: &str| RuleError::BadScenario(why.to_owned());
        if scenario.route.segments.len() < 2 {
            return Err(bad("the route is too short"));
        }
        let modules = Modules::new(&scenario.modules, &scenario.faults, &scenario.tuning);
        let start = usize::from(modules.late_clearance);
        if scenario.descent.steps.len() < start + 2 {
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
        descent.current = start;
        let mut panel = Panel::base();
        modules.adapt(&mut panel);
        Ok(Self {
            panel,
            route,
            descent,
            hands: SeatMap::default(),
            reserve: SeatMap::default(),
            tilt: 0,
            low: tuning.start_low,
            high: tuning.start_high,
            brake_rating: 0,
            focus: 0,
            retry: 0,
            retry_supply: tuning.retry_tokens,
            traffic_supply,
            final_speed: None,
            round: u16::try_from(start + 1).unwrap_or(1),
            modules,
            abilities: Abilities::default(),
            placement_started: Duration::ZERO,
            tuning,
        })
    }

    fn die(&self, seat: Seat, die: DieId) -> Result<Die, RuleError> {
        self.hands
            .get(seat)
            .iter()
            .find(|d| d.id == die)
            .copied()
            .ok_or(RuleError::NoSuchDie(die))
    }

    /// Whether `seat` may put `value` from `source` on `slot`.
    pub(crate) fn check_slot(
        &self,
        seat: Seat,
        value: u8,
        slot: SlotId,
        source: Source,
    ) -> Result<(), RuleError> {
        self.panel.check(seat, value, slot)?;
        self.modules.check(seat, value, slot, source)
    }

    /// The most Focus tokens the crew may hold.
    pub(crate) fn focus_capacity(&self) -> u8 {
        let thermos = u8::from(self.abilities.has(AbilityId::SpareThermos));
        self.tuning.focus_capacity.saturating_add(thermos)
    }

    /// The value `seat`'s die would have on `slot` after `focus`, if the placement is legal.
    /// `far`: a Comms die reaching one segment further (Tower Liaison).
    pub(crate) fn check_place(
        &self,
        seat: Seat,
        die: DieId,
        slot: SlotId,
        focus: i8,
        far: bool,
    ) -> Result<u8, RuleError> {
        let die = self.die(seat, die)?;
        if slot.station == StationKind::Training {
            return Err(RuleError::TrainingNeedsToken);
        }
        if far
            && (slot.station != StationKind::Comms || !self.abilities.has(AbilityId::TowerLiaison))
        {
            return Err(RuleError::NotAvailable(AbilityId::TowerLiaison));
        }
        let value = focused(die.value, focus, self.focus)?;
        self.check_slot(seat, value, slot, Source::Die)?;
        Ok(value)
    }

    /// Place `seat`'s die on `slot` and resolve the slot's effect.
    pub(crate) fn place(
        &mut self,
        seat: Seat,
        (die, slot, focus, far): (DieId, SlotId, i8, bool),
        fx: &mut Fx<'_, '_>,
    ) -> Result<Flow, RuleError> {
        let value = self.check_place(seat, die, slot, focus, far)?;
        self.hands.get_mut(seat).retain(|d| d.id != die);
        self.focus = self.focus.saturating_sub(focus.unsigned_abs());
        self.occupy(seat, slot, value)?;
        fx.emit(Event::DiePlaced {
            seat,
            slot,
            value,
            focus,
        });
        Ok(self.effect(slot, value, far, fx))
    }

    /// The die value and the token, if `seat` may put `die` on their Training slot and the
    /// next trainee token on `token_slot` (Trainee).
    pub(crate) fn check_train(
        &self,
        seat: Seat,
        die: DieId,
        token_slot: SlotId,
    ) -> Result<(u8, u8), RuleError> {
        let value = self.die(seat, die)?.value;
        self.check_slot(seat, value, Trainee::slot(seat), Source::Die)?;
        let token = self
            .modules
            .trainee
            .as_ref()
            .and_then(|t| t.next_for(seat))
            .ok_or(RuleError::CannotTrain)?;
        self.check_slot(seat, token, token_slot, Source::Token)?;
        Ok((value, token))
    }

    /// Put `seat`'s die on their Training slot, then the next trainee token on `token_slot`,
    /// and resolve the token's slot.
    pub(crate) fn train(
        &mut self,
        seat: Seat,
        die: DieId,
        token_slot: SlotId,
        fx: &mut Fx<'_, '_>,
    ) -> Result<Flow, RuleError> {
        let (value, token) = self.check_train(seat, die, token_slot)?;
        self.hands.get_mut(seat).retain(|d| d.id != die);
        let training = Trainee::slot(seat);
        self.occupy(seat, training, value)?;
        fx.emit(Event::DiePlaced {
            seat,
            slot: training,
            value,
            focus: 0,
        });
        if let Some(trainee) = &mut self.modules.trainee {
            trainee.take(seat);
        }
        self.occupy(seat, token_slot, token)?;
        fx.emit(Event::TokenPlaced {
            seat,
            slot: token_slot,
            value: token,
        });
        Ok(self.effect(token_slot, token, false, fx))
    }

    fn occupy(&mut self, seat: Seat, slot: SlotId, value: u8) -> Result<(), RuleError> {
        let target = self
            .panel
            .slot_mut(slot)
            .ok_or(RuleError::Internal("checked slot vanished"))?;
        target.occupant = Some(Placed { seat, value });
        Ok(())
    }

    /// The effect of `value` placed on `slot` (rules §3.2, §8).
    fn effect(&mut self, slot: SlotId, value: u8, far: bool, fx: &mut Fx<'_, '_>) -> Flow {
        if self.modules.disabled(slot) {
            fx.emit(Event::Disabled { slot });
            return Ok(());
        }
        match slot.station {
            StationKind::Attitude => self.attitude(fx),
            StationKind::Thrust => self.thrust(fx),
            StationKind::Comms => {
                self.comms(value.saturating_sub(u8::from(!far)), fx);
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
                if self.focus < self.focus_capacity() {
                    self.focus += 1;
                    fx.emit(Event::FocusGained { total: self.focus });
                }
                Ok(())
            }
            StationKind::Fuel => {
                if let Some(fuel) = &mut self.modules.fuel {
                    fuel.fed = true;
                }
                self.burn(i16::from(value), fx)
            }
            StationKind::Training => Ok(()),
            StationKind::IcyRung => {
                self.icy_rung(slot, fx);
                Ok(())
            }
            StationKind::Fault => {
                if let (Some(faults), Some(fault)) =
                    (&mut self.modules.faults, FaultId::of_slot(slot))
                {
                    faults.active.retain(|f| *f != fault);
                    fx.emit(Event::FaultCleared { fault });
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

    /// Attitude, once both dice are placed (rules §3.2); then the wind dial turns (§8.4).
    fn attitude(&mut self, fx: &mut Fx<'_, '_>) -> Flow {
        let Some((cpt, fo)) = self.panel.pair(StationKind::Attitude) else {
            return Ok(());
        };
        let steady = self.abilities.disarm(AbilityId::SteadyHands);
        if steady {
            fx.emit(Event::AbilityApplied {
                ability: AbilityId::SteadyHands,
            });
        }
        if cpt != fo {
            let from = self.tilt;
            // Toward the seat that played the higher die: Captain negative, First Officer
            // positive. Steady Hands takes 1 off the change.
            let raw = i16::from(fo) - i16::from(cpt);
            let change = raw.signum() * (raw.abs() - i16::from(steady)).max(0);
            self.tilt = clamp_i8(i16::from(from) + change);
            fx.emit(Event::TiltChanged {
                from,
                to: self.tilt,
            });
            if self.tilt.abs() > self.tuning.max_tilt {
                return Err(LossReason::Stall);
            }
        }
        if let Some(wind) = &mut self.modules.wind {
            wind.turn(self.tilt);
            fx.emit(Event::DialTurned {
                position: wind.position,
                modifier: wind.modifier(),
            });
        }
        Ok(())
    }

    /// Thrust, once both dice are placed (rules §3.2), with the wind (§8.4) and a fuel leak
    /// (§8.2).
    fn thrust(&mut self, fx: &mut Fx<'_, '_>) -> Flow {
        let Some((cpt, fo)) = self.panel.pair(StationKind::Thrust) else {
            return Ok(());
        };
        let wind = self
            .modules
            .wind
            .as_ref()
            .map_or(0, |w| i16::from(w.modifier()));
        let speed = u8::try_from((i16::from(cpt) + i16::from(fo) + wind).max(0)).unwrap_or(u8::MAX);
        if self.descent.is_final() {
            self.final_speed = Some(speed);
            fx.emit(Event::FinalSpeed { speed });
        } else {
            let mut advance = speed_to_advance(speed, self.low, self.high);
            if self.abilities.disarm(AbilityId::FeatheredThrottle)
                && cpt.abs_diff(fo) == 1
                && advance > 0
            {
                advance -= 1;
                fx.emit(Event::AbilityApplied {
                    ability: AbilityId::FeatheredThrottle,
                });
            }
            fx.emit(Event::SpeedResolved { speed, advance });
            self.advance(advance, fx)?;
        }
        if self.modules.fuel.as_ref().is_some_and(|f| f.leak) {
            self.burn(i16::from(cpt.abs_diff(fo)) + 1, fx)?;
        }
        Ok(())
    }

    /// Burn `amount` fuel; running out loses (rules §8.1).
    pub(crate) fn burn(&mut self, amount: i16, fx: &mut Fx<'_, '_>) -> Flow {
        let Some(fuel) = &mut self.modules.fuel else {
            return Ok(());
        };
        fuel.level = fuel.level.saturating_sub(amount);
        fx.emit(Event::FuelChanged { level: fuel.level });
        if fuel.level <= 0 {
            return Err(LossReason::OutOfFuel);
        }
        Ok(())
    }

    /// A die on the Icy Brake ladder completes its rung when the other slot of the rung holds
    /// one too (rules §8.5).
    fn icy_rung(&mut self, slot: SlotId, fx: &mut Fx<'_, '_>) {
        let pair = SlotId::new(StationKind::IcyRung, slot.index ^ 1);
        if self.panel.slot(pair).is_none_or(|s| s.occupant.is_none()) {
            return;
        }
        for id in [slot, pair] {
            if let Some(target) = self.panel.slot_mut(id) {
                target.deployed = true;
            }
        }
        let Some(icy) = &mut self.modules.icy else {
            return;
        };
        let rung = usize::from(slot.index / 2);
        icy.completed = icy.completed.max(rung + 1);
        fx.emit(Event::RungCompleted { rung });
        self.brake_rating = if icy.done() {
            icy.final_rating
        } else {
            icy.rungs.get(rung).copied().unwrap_or(0)
        };
        fx.emit(Event::BrakesChanged {
            rating: self.brake_rating,
        });
    }

    /// Reveal a random hidden fault: its token becomes a slot (rules §8.9).
    pub(crate) fn reveal_fault(&mut self, fx: &mut Fx<'_, '_>) -> Option<FaultId> {
        let faults = self.modules.faults.as_mut()?;
        if faults.hidden.is_empty() {
            return None;
        }
        let index = fx.ctx.rng.random_range(0..faults.hidden.len());
        let fault = faults.hidden.remove(index);
        faults.active.push(fault);
        let (seat, value) = fault.cleared_by();
        let id = fault.slot();
        self.panel.slots.push(Slot::new(
            id.station,
            id.index,
            SeatRule::Only(seat),
            ValueSet::of(&[value]),
        ));
        fx.emit(Event::FaultRevealed { fault });
        Some(fault)
    }

    /// Cancel `fault` as it is revealed (Calm Voice): it and its token go.
    pub(crate) fn cancel_fault(&mut self, fault: FaultId, fx: &mut Fx<'_, '_>) {
        if let Some(faults) = &mut self.modules.faults {
            faults.active.retain(|f| *f != fault);
        }
        self.panel.slots.retain(|s| s.id != fault.slot());
        fx.emit(Event::FaultCancelled { fault });
    }

    /// Whether `seat` could put any die on Comms now (for Cross-Check).
    pub(crate) fn can_use_comms(&self, seat: Seat) -> bool {
        let tokens = i8::try_from(self.focus).unwrap_or(i8::MAX);
        self.hands.get(seat).iter().any(|die| {
            self.panel.station(StationKind::Comms).any(|slot| {
                (-tokens..=tokens).any(|focus| {
                    self.check_place(seat, die.id, slot.id, focus, false)
                        .is_ok()
                })
            })
        })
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

    /// Comms: clear one traffic token `ahead` segments ahead.
    fn comms(&mut self, ahead: u8, fx: &mut Fx<'_, '_>) {
        let target = self.route.current + usize::from(ahead);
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
            events: Vec::new(),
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
                        weather: Vec::new(),
                    })
                    .collect(),
                current: 0,
            },
            modules: Vec::new(),
            abilities: 0,
            chosen: Vec::new(),
            faults: Vec::new(),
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
        core.place(seat, (DieId(die), slot, 0, false), &mut fx)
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
        assert_eq!(
            core.check_place(FO, DieId(3), id(Comms, 1), 2, false),
            Ok(6)
        );
        core.place(FO, (DieId(3), id(Comms, 1), -2, false), &mut fx)?
            .ok();
        assert_eq!(core.focus, 1);
        assert_eq!(
            core.check_place(FO, DieId(3), id(Comms, 2), 0, false),
            Err(RuleError::NoSuchDie(DieId(3)))
        );
        Ok(())
    }
}
