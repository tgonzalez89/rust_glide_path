//! The state the rules touch, and the station effects.

use std::time::Duration;

use rand::RngExt;
use tabletop_core::{Ctx, Events, Visible};

use crate::abilities::{Abilities, AbilityId};
use crate::data::Scenario;
use crate::events::Event;
use crate::flight::{Descent, Route};
use crate::formulas::{comms_reach, leak_burn, speed_to_advance, thrust_speed, tilt_change};
use crate::game::GlidePath;
use crate::modules::{FaultId, Modules, Trainee};
use crate::outcome::{LossReason, RuleError};
use crate::panel::{Panel, Placed, Slot};
use crate::placing::Placing;
use crate::tuning::Tuning;
use crate::types::{Die, DieId, MAX_FACE, MIN_FACE, Seat, SeatMap, SlotId, StationKind, ValueSet};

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

    /// `seat` rerolled `dice`: the new values to them, how many to the others.
    pub(crate) fn rerolled(&mut self, seat: Seat, dice: Vec<Die>) {
        self.others(
            seat,
            Event::RerollCount {
                seat,
                count: dice.len(),
            },
        );
        self.private(seat, Event::Rerolled { seat, dice });
    }

    /// Roll a die.
    pub(crate) fn roll(&mut self) -> u8 {
        self.ctx.rng.random_range(MIN_FACE..=MAX_FACE)
    }
}

/// Everything the rules touch, except the phase.
#[derive(Debug, Clone)]
pub(crate) struct Core {
    pub(crate) scenario_id: String,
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
    /// Game time when this round's dice were rolled (Timer).
    pub(crate) placement_started: Duration,
    pub(crate) tuning: Tuning,
}

/// A die from a hand going on a slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Placement {
    pub(crate) die: DieId,
    pub(crate) slot: SlotId,
    /// Net Focus adjustment (costs its size in tokens).
    pub(crate) focus: i8,
}

impl Core {
    /// The state at setup (rules §6), before the modules' random setup.
    pub(crate) fn new(scenario: &Scenario) -> Result<Self, RuleError> {
        let bad = |why: &str| RuleError::BadScenario(why.to_owned());
        scenario.validate().map_err(RuleError::BadScenario)?;
        let modules = Modules::new(&scenario.modules, &scenario.tuning, scenario.wind_reverse);
        let start = if modules.late_clearance {
            scenario.late_clearance_offset
        } else {
            0
        };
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
        for step in descent.steps.iter_mut().take(start) {
            step.retry = false;
        }
        let track_retry = u8::try_from(descent.steps.iter().filter(|step| step.retry).count())
            .map_err(|_| bad("too many Retry tokens on the altitude track"))?;
        let retry_supply = tuning
            .retry_tokens
            .checked_sub(track_retry)
            .ok_or_else(|| bad("more Retry tokens on the altitude track than available"))?;
        let mut panel = Panel::base();
        modules.adapt(&mut panel);
        Ok(Self {
            scenario_id: scenario.id.clone(),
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
            retry_supply,
            traffic_supply,
            final_speed: None,
            round: u16::try_from(start + 1)
                .map_err(|_| bad("Late Clearance offset exceeds the round counter"))?,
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

    /// `seat`'s die `die`, to change it.
    pub(crate) fn die_mut(&mut self, seat: Seat, die: DieId) -> Result<&mut Die, RuleError> {
        self.hands
            .get_mut(seat)
            .iter_mut()
            .find(|d| d.id == die)
            .ok_or(RuleError::NoSuchDie(die))
    }

    /// The placement rules as they stand.
    pub(crate) const fn placing(&self) -> Placing<'_> {
        Placing {
            panel: &self.panel,
            modules: &self.modules,
            focus: self.focus,
        }
    }

    /// The most Focus tokens the crew may hold.
    pub(crate) fn focus_capacity(&self) -> u8 {
        self.tuning.focus_capacity
    }

    /// The value `seat`'s die would have once placed, if the placement is legal.
    pub(crate) fn check_place(&self, seat: Seat, placement: Placement) -> Result<u8, RuleError> {
        if self.placements_left(seat) == 0 {
            return Err(RuleError::NotNow);
        }
        let Placement { die, slot, focus } = placement;
        let die = self.die(seat, die)?;
        self.placing().value(seat, die, slot, focus)
    }

    /// Place `seat`'s die and resolve the slot's effect.
    pub(crate) fn place(
        &mut self,
        seat: Seat,
        placement: Placement,
        fx: &mut Fx<'_, '_>,
    ) -> Result<Flow, RuleError> {
        let value = self.check_place(seat, placement)?;
        let Placement { die, slot, focus } = placement;
        self.hands.get_mut(seat).retain(|d| d.id != die);
        self.focus = self.focus.saturating_sub(focus.unsigned_abs());
        self.occupy(seat, slot, value, false)?;
        fx.emit(Event::DiePlaced {
            seat,
            slot,
            value,
            focus,
        });
        Ok(self.effect(slot, value, fx))
    }

    pub(crate) fn place_traffic(
        &mut self,
        value: u8,
        slot: SlotId,
        focus: i8,
        fx: &mut Fx<'_, '_>,
    ) -> Result<Flow, RuleError> {
        let (owner, value) = self.placing().traffic_value(value, slot, focus)?;
        self.focus -= focus.unsigned_abs();
        self.occupy(owner, slot, value, false)?;
        let target = self
            .panel
            .slot_mut(slot)
            .ok_or(RuleError::Internal("checked slot vanished"))?;
        if let Some(piece) = &mut target.occupant {
            piece.traffic_die = true;
        }
        fx.emit(Event::DiePlaced {
            seat: Seat::FirstOfficer,
            slot,
            value,
            focus,
        });
        Ok(self.effect(slot, value, fx))
    }

    /// The die value and the token, if `seat` may put `die` on their Training slot and the
    /// next trainee token on `token_slot` (Trainee).
    pub(crate) fn check_train(
        &self,
        seat: Seat,
        die: DieId,
        token_slot: SlotId,
    ) -> Result<(u8, u8), RuleError> {
        if self.placements_left(seat) == 0 {
            return Err(RuleError::NotNow);
        }
        let die = self.die(seat, die)?;
        self.placing().train(seat, die, token_slot)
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
        self.occupy(seat, training, value, false)?;
        fx.emit(Event::DiePlaced {
            seat,
            slot: training,
            value,
            focus: 0,
        });
        if let Some(trainee) = &mut self.modules.trainee {
            trainee.take(seat);
        }
        self.occupy(seat, token_slot, token, true)?;
        fx.emit(Event::TokenPlaced {
            seat,
            slot: token_slot,
            value: token,
        });
        Ok(self.effect(token_slot, token, fx))
    }

    fn occupy(
        &mut self,
        seat: Seat,
        slot: SlotId,
        value: u8,
        trainee_token: bool,
    ) -> Result<(), RuleError> {
        let target = self
            .panel
            .slot_mut(slot)
            .ok_or(RuleError::Internal("checked slot vanished"))?;
        target.occupant = Some(Placed {
            live: !self.modules.disabled(slot),
            trainee_token,
            ..Placed::new(seat, value)
        });
        Ok(())
    }

    /// The effect of `value` placed on `slot` (rules §3.2, §8).
    fn effect(&mut self, slot: SlotId, value: u8, fx: &mut Fx<'_, '_>) -> Flow {
        if self.modules.disabled(slot) {
            fx.emit(Event::Disabled { slot });
            return Ok(());
        }
        match slot.station {
            StationKind::Attitude => self.attitude(fx),
            StationKind::Thrust => self.thrust(fx),
            StationKind::Comms => {
                self.comms(comms_reach(value), fx);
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
        if cpt == fo
            && self.abilities.has(AbilityId::Control)
            && self.station_has_two_dice(StationKind::Attitude)
            && self.focus < self.focus_capacity()
        {
            self.focus += 1;
            fx.emit(Event::AbilityApplied {
                ability: AbilityId::Control,
            });
            fx.emit(Event::FocusGained { total: self.focus });
        }
        if cpt != fo {
            let from = self.tilt;
            self.tilt = clamp_i8(i16::from(from) + tilt_change(cpt, fo));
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
        if cpt == fo
            && self.abilities.has(AbilityId::Mastery)
            && self.station_has_two_dice(StationKind::Thrust)
            && self.retry_supply > 0
        {
            self.retry_supply -= 1;
            self.retry += 1;
            fx.emit(Event::AbilityApplied {
                ability: AbilityId::Mastery,
            });
            fx.emit(Event::RetryCollected);
        }
        let speed = thrust_speed(cpt, fo, self.modules.wind_modifier());
        if self.descent.is_final() {
            self.final_speed = Some(speed);
            fx.emit(Event::FinalSpeed { speed });
        } else {
            let advance = speed_to_advance(speed, self.low, self.high);
            fx.emit(Event::SpeedResolved { speed, advance });
            self.advance(advance, fx)?;
        }
        if self.modules.fuel.as_ref().is_some_and(|f| f.leak) {
            self.burn(leak_burn(cpt, fo), fx)?;
        }
        Ok(())
    }

    fn station_has_two_dice(&self, station: StationKind) -> bool {
        self.panel
            .station(station)
            .filter(|slot| {
                slot.occupant
                    .is_some_and(|piece| piece.live && !piece.trainee_token)
            })
            .count()
            == 2
    }

    /// Burn `amount` fuel; running out loses (rules §8.1).
    pub(crate) fn burn(&mut self, amount: i16, fx: &mut Fx<'_, '_>) -> Flow {
        let Some(fuel) = &mut self.modules.fuel else {
            return Ok(());
        };
        fuel.level = fuel.level.saturating_sub(amount).max(-1);
        fx.emit(Event::FuelChanged { level: fuel.level });
        if fuel.level < 0 {
            return Err(LossReason::OutOfFuel);
        }
        Ok(())
    }

    /// Apply the unfed Fuel penalty at the end of the round.
    pub(crate) fn end_fuel(&mut self, fx: &mut Fx<'_, '_>) -> Flow {
        let starved = self.modules.fuel.as_mut().is_some_and(|fuel| {
            let starved = !fuel.leak && !fuel.fed;
            fuel.fed = false;
            starved
        });
        if starved {
            self.burn(self.tuning.fuel_penalty, fx)?;
        }
        Ok(())
    }

    /// A die on the Icy Brake ladder completes its rung when the other slot of the rung holds
    /// one too (rules §8.5).
    fn icy_rung(&mut self, slot: SlotId, fx: &mut Fx<'_, '_>) {
        let pair = slot.rung_partner();
        if self
            .panel
            .slot(pair)
            .is_none_or(|s| !s.occupant.is_some_and(|p| p.live))
        {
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
        let rung = slot.rung();
        self.brake_rating = icy.complete(rung);
        fx.emit(Event::RungCompleted { rung });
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
            seat,
            ValueSet::of(&[value]),
        ));
        fx.emit(Event::FaultRevealed { fault });
        Some(fault)
    }

    /// How many dice `seat` may still place, including future reserve dice.
    pub(crate) fn placements_left(&self, seat: Seat) -> usize {
        let dice = self.hands.get(seat).len() + usize::from(*self.reserve.get(seat));
        dice.saturating_sub(usize::from(self.modules.engine_out))
    }

    /// Whether `seat` could place any die at all now (with some Focus, or by training).
    pub(crate) fn can_place(&self, seat: Seat) -> bool {
        self.placements_left(seat) > 0
            && self
                .placing()
                .any_fits(seat, self.hands.get(seat), |_| true)
    }

    /// Fly `steps` segments, checking each segment as it is left (rules §5.2).
    pub(crate) fn advance(&mut self, steps: u8, fx: &mut Fx<'_, '_>) -> Flow {
        for _ in 0..steps {
            let from = self.route.current;
            self.route.check_leave(from, self.tilt)?;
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

fn clamp_i8(value: i16) -> i8 {
    i8::try_from(value).unwrap_or(if value < 0 { i8::MIN } else { i8::MAX })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{CPT, FO, core, ctx, hand, rng, segment, slot};
    use crate::types::StationKind::{Attitude, Brakes, Comms, Flaps, Focus, Gear, Thrust};

    /// Place die `die` of `seat` and return the flow.
    fn place(core: &mut Core, seat: Seat, die: u8, slot: SlotId) -> Result<Flow, RuleError> {
        let mut rng = rng();
        let mut ctx = ctx(&mut rng);
        let mut fx = Fx::new(&mut ctx);
        core.place(
            seat,
            Placement {
                die: DieId(die),
                slot,
                focus: 0,
            },
            &mut fx,
        )
    }

    #[test]
    fn attitude_tilts_toward_the_higher_die() -> Result<(), RuleError> {
        let mut core = core(vec![segment(0), segment(0)], 3);
        hand(&mut core, CPT, &[2]);
        hand(&mut core, FO, &[3]);
        assert_eq!(place(&mut core, CPT, 0, slot(Attitude, 0))?, Ok(()));
        assert_eq!(core.tilt, 0);
        assert_eq!(place(&mut core, FO, 0, slot(Attitude, 1))?, Ok(()));
        assert_eq!(core.tilt, 1);
        Ok(())
    }

    #[test]
    fn too_much_tilt_stalls() -> Result<(), RuleError> {
        let mut core = core(vec![segment(0), segment(0)], 3);
        hand(&mut core, CPT, &[6]);
        hand(&mut core, FO, &[3]);
        place(&mut core, FO, 0, slot(Attitude, 1))?.ok();
        assert_eq!(
            place(&mut core, CPT, 0, slot(Attitude, 0))?,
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
        place(&mut clear, CPT, 0, slot(Thrust, 0))?.ok();
        // 10 > high 8: two segments; entering traffic is fine.
        assert_eq!(place(&mut clear, FO, 0, slot(Thrust, 1))?, Ok(()));
        assert_eq!(clear.route.current, 2);

        let mut busy = core(vec![segment(0), segment(1), segment(0)], 3);
        hand(&mut busy, CPT, &[5]);
        hand(&mut busy, FO, &[5]);
        place(&mut busy, CPT, 0, slot(Thrust, 0))?.ok();
        assert_eq!(
            place(&mut busy, FO, 0, slot(Thrust, 1))?,
            Err(LossReason::Collision)
        );
        Ok(())
    }

    #[test]
    fn slow_thrust_stays_put() -> Result<(), RuleError> {
        let mut slow = core(vec![segment(1), segment(0)], 3);
        hand(&mut slow, CPT, &[1]);
        hand(&mut slow, FO, &[2]);
        place(&mut slow, CPT, 0, slot(Thrust, 0))?.ok();
        // Speed 3 < low 5: no advance, so no collision check.
        assert_eq!(place(&mut slow, FO, 0, slot(Thrust, 1))?, Ok(()));
        assert_eq!(slow.route.current, 0);
        Ok(())
    }

    #[test]
    fn leaving_the_runway_overshoots() -> Result<(), RuleError> {
        let mut core = core(vec![segment(0), segment(0)], 3);
        core.route.current = 1;
        hand(&mut core, CPT, &[3]);
        hand(&mut core, FO, &[3]);
        place(&mut core, CPT, 0, slot(Thrust, 0))?.ok();
        assert_eq!(
            place(&mut core, FO, 0, slot(Thrust, 1))?,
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
        place(&mut core, CPT, 0, slot(Thrust, 0))?.ok();
        assert_eq!(
            place(&mut core, FO, 0, slot(Thrust, 1))?,
            Err(LossReason::OffCourse)
        );
        Ok(())
    }

    #[test]
    fn a_double_advance_checks_the_segment_in_between() -> Result<(), RuleError> {
        let mut narrow = segment(0);
        narrow.heading = Some(vec![1]);
        let mut bent = core(vec![segment(0), narrow, segment(0), segment(0)], 3);
        hand(&mut bent, CPT, &[5]);
        hand(&mut bent, FO, &[5]);
        place(&mut bent, CPT, 0, slot(Thrust, 0))?.ok();
        // Two segments: the first leaves on any tilt, the second needs tilt 1.
        assert_eq!(
            place(&mut bent, FO, 0, slot(Thrust, 1))?,
            Err(LossReason::OffCourse)
        );
        assert_eq!(bent.route.current, 1);

        // From the segment before the runway, two segments go past it.
        let mut late = core(vec![segment(0), segment(0), segment(0)], 3);
        late.route.current = 1;
        hand(&mut late, CPT, &[5]);
        hand(&mut late, FO, &[5]);
        place(&mut late, CPT, 0, slot(Thrust, 0))?.ok();
        assert_eq!(
            place(&mut late, FO, 0, slot(Thrust, 1))?,
            Err(LossReason::Overshoot)
        );
        assert_eq!(late.route.current, 2);
        Ok(())
    }

    #[test]
    fn final_round_thrust_records_the_speed() -> Result<(), RuleError> {
        let mut core = core(vec![segment(0), segment(0)], 2);
        core.descent.current = 1;
        hand(&mut core, CPT, &[3]);
        hand(&mut core, FO, &[4]);
        place(&mut core, CPT, 0, slot(Thrust, 0))?.ok();
        assert_eq!(place(&mut core, FO, 0, slot(Thrust, 1))?, Ok(()));
        assert_eq!((core.final_speed, core.route.current), (Some(7), 0));
        Ok(())
    }

    #[test]
    fn comms_clears_traffic_ahead() -> Result<(), RuleError> {
        let mut core = core(vec![segment(0), segment(0), segment(2)], 3);
        let supply = core.traffic_supply;
        hand(&mut core, FO, &[3, 6]);
        place(&mut core, FO, 0, slot(Comms, 1))?.ok();
        assert_eq!(core.route.segments.get(2).map(|s| s.traffic), Some(1));
        assert_eq!(core.traffic_supply, supply + 1);
        // Beyond the runway: no effect.
        place(&mut core, FO, 1, slot(Comms, 2))?.ok();
        assert_eq!(core.route.traffic(), 1);
        Ok(())
    }

    #[test]
    fn gear_flaps_and_brakes_deploy_once() -> Result<(), RuleError> {
        let mut core = core(vec![segment(0), segment(0)], 3);
        hand(&mut core, CPT, &[1, 2, 4]);
        hand(&mut core, FO, &[1]);
        place(&mut core, CPT, 0, slot(Gear, 0))?.ok();
        place(&mut core, FO, 0, slot(Flaps, 0))?.ok();
        place(&mut core, CPT, 1, slot(Brakes, 0))?.ok();
        assert_eq!((core.low, core.high, core.brake_rating), (6, 9, 2));
        core.panel.clear();
        // A die on a deployed slot is legal but does nothing.
        place(&mut core, CPT, 2, slot(Brakes, 1))?.ok();
        assert_eq!(core.brake_rating, 4);
        hand(&mut core, CPT, &[2]);
        place(&mut core, CPT, 0, slot(Gear, 0))?.ok();
        assert_eq!(core.low, 6);
        Ok(())
    }

    #[test]
    fn focus_is_gained_up_to_capacity_and_spent() -> Result<(), RuleError> {
        let mut core = core(vec![segment(0), segment(0)], 3);
        hand(&mut core, FO, &[1, 1, 1, 4]);
        for (die, index) in [(0, 0), (1, 1), (2, 2)] {
            place(&mut core, FO, die, slot(Focus, index))?.ok();
        }
        assert_eq!(core.focus, 3);
        core.panel.clear();
        hand(&mut core, FO, &[1, 1, 1, 4]);
        place(&mut core, FO, 0, slot(Focus, 0))?.ok();
        assert_eq!(core.focus, 3);
        // A 4 spent up to a 6 for Flaps 4? Flaps 4 needs order; Comms takes anything.
        let mut rng = rng();
        let mut ctx = ctx(&mut rng);
        let mut fx = Fx::new(&mut ctx);
        assert_eq!(
            core.check_place(
                FO,
                Placement {
                    die: DieId(3),
                    slot: slot(Comms, 1),
                    focus: 2,
                }
            ),
            Ok(6)
        );
        core.place(
            FO,
            Placement {
                die: DieId(3),
                slot: slot(Comms, 1),
                focus: -2,
            },
            &mut fx,
        )?
        .ok();
        assert_eq!(core.focus, 1);
        assert_eq!(
            core.check_place(
                FO,
                Placement {
                    die: DieId(3),
                    slot: slot(Comms, 2),
                    focus: 0,
                }
            ),
            Err(RuleError::NoSuchDie(DieId(3)))
        );
        Ok(())
    }
}
