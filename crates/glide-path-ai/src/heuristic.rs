//! A computer pilot that scores each legal action from its own view.
//!
//! An action scores what it does now plus the best use of the dice left in hand (the open
//! controls first, the other dice on their best slot). It never sees the partner's dice: for the
//! first die of a pair (Attitude, Thrust, an icy rung) it assumes the partner plays the best of
//! the dice they hold, drawn at random.

use glide_path_rules::{
    AbilityUse, Action, CockpitView, Die, DieId, FaultId, MAX_FACE, MIN_FACE, Phase, Placed, Seat,
    SlotId, StationKind, comms_reach, focused, leak_burn, speed_to_advance, thrust_speed,
};
use rand::{RngExt, SeedableRng};
use tabletop_core::{GameRng, LegalActions};
use tabletop_session::{SeatStatus, Strategy};

use crate::weights::Weights;

/// A score that means "this loses the game".
const LOSS: i32 = -10_000;
/// A die with nowhere useful to go.
const WASTED: i32 = -15;
/// The worst a single partner face counts for when guessing (they may still have Focus).
const WORST_FACE: i32 = -1000;
/// Faces on a die.
const FACES: i64 = 6;
/// Scores every legal action and plays the best (ties broken at random).
#[derive(Debug)]
pub struct Heuristic {
    rng: GameRng,
    /// Fixed weights, or `None` to pick them from the active modules.
    weights: Option<Weights>,
}

impl Heuristic {
    /// A heuristic pilot breaking ties with this seed, weighing things as suits the scenario's
    /// modules ([`Weights::for_modules`]).
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self {
            rng: GameRng::seed_from_u64(seed),
            weights: None,
        }
    }

    /// A heuristic pilot that always uses `weights` (for tuning).
    #[must_use]
    pub fn with_weights(seed: u64, weights: Weights) -> Self {
        Self {
            rng: GameRng::seed_from_u64(seed),
            weights: Some(weights),
        }
    }
}

impl Strategy<glide_path_rules::GlidePath> for Heuristic {
    fn choose(
        &mut self,
        view: &CockpitView,
        _status: &SeatStatus<glide_path_rules::GlidePath>,
    ) -> Option<Action> {
        let actions = view.legal_actions();
        let weights = self
            .weights
            .unwrap_or_else(|| Weights::for_modules(&view.modules));
        let w = &weights;
        if let Phase::Reroll { .. } = view.phase {
            let reroll = reroll_choice(w, view);
            if actions.contains(&reroll) {
                return Some(reroll);
            }
        }
        let scored: Vec<(i32, Action)> = actions
            .into_iter()
            .map(|a| (score(w, view, &a), a))
            .collect();
        let best = scored.iter().map(|(s, _)| *s).max()?;
        let top: Vec<Action> = scored
            .into_iter()
            .filter(|(s, _)| *s == best)
            .map(|(_, a)| a)
            .collect();
        let pick = self.rng.random_range(0..top.len());
        top.get(pick).cloned()
    }
}

/// How good `action` looks from `view` (higher is better).
pub(crate) fn score(w: &Weights, view: &CockpitView, action: &Action) -> i32 {
    match action {
        Action::Ready | Action::SubmitReroll { .. } => 0,
        Action::DeclineAbility => LOSS,
        Action::PlaceDie { die, slot, focus } => placement(w, view, *die, *slot, *focus),
        Action::Train { die, token_slot } => train(w, view, *die, *token_slot),
        Action::SpendRetry => {
            // Worth it when nothing in hand places well.
            if best_local(w, view) < 0 { 15 } else { -20 }
        }
        Action::UseAbility(using) => ability(w, view, *using),
        Action::PlaceTraffic { slot, focus } => {
            if let Phase::Window {
                window: glide_path_rules::Window::Synchronisation { value, .. },
                ..
            } = view.phase
            {
                let Ok(adjusted) = focused(value, *focus, view.focus_tokens) else {
                    return LOSS;
                };
                let occupied_fo = view
                    .panel
                    .station(slot.station)
                    .filter_map(|s| s.occupant)
                    .find(|placed| placed.seat == Seat::FirstOfficer);
                let captain_slot = view
                    .panel
                    .slots
                    .iter()
                    .any(|s| s.id == *slot && !s.seat.allows(Seat::FirstOfficer));
                let result = if is_control(slot.station) && captain_slot {
                    if let Some(fo) = occupied_fo {
                        pair(w, view, slot.station, fo.value, adjusted) + 40
                    } else {
                        let mut captain_view = view.clone();
                        captain_view.me = Seat::Captain;
                        captain_view.partner_dice = view.hand.len();
                        captain_view.partner_reserve = view.reserve;
                        effect(w, &captain_view, *slot, adjusted)
                    }
                } else {
                    effect(w, view, *slot, adjusted)
                };
                result - 4 * i32::from(focus.unsigned_abs())
            } else {
                LOSS
            }
        }
        Action::ExchangeDie { die } => {
            let mut exchanged = view.clone();
            if let Phase::Window {
                window: glide_path_rules::Window::WorkingTogether { value, .. },
                ..
            } = view.phase
                && let Some(target) = exchanged.hand.iter_mut().find(|d| d.id == *die)
            {
                target.value = value;
                die_value(w, &exchanged, *die) - die_value(w, view, *die)
            } else {
                LOSS
            }
        }
    }
}

fn die(view: &CockpitView, id: DieId) -> Option<Die> {
    view.hand.iter().find(|d| d.id == id).copied()
}

/// Slots a die may go on, Training aside (that is the Train action).
fn usable(view: &CockpitView, value: u8) -> impl Iterator<Item = SlotId> + '_ {
    view.panel
        .slots
        .iter()
        .filter(move |s| {
            s.id.station != StationKind::Training && view.value_fits(value, s.id).is_ok()
        })
        .map(|s| s.id)
}

/// What a die is worth right now, ignoring the rest of the hand.
fn die_value(w: &Weights, view: &CockpitView, id: DieId) -> i32 {
    let Some(die) = die(view, id) else {
        return 0;
    };
    usable(view, die.value)
        .map(|slot| effect(w, view, slot, die.value))
        .max()
        .unwrap_or(LOSS / 2)
}

/// The best die's worth right now.
fn best_local(w: &Weights, view: &CockpitView) -> i32 {
    view.hand
        .iter()
        .map(|d| die_value(w, view, d.id))
        .max()
        .unwrap_or(0)
}

/// The best placement score available now, the rest of the hand included.
fn best_placement(w: &Weights, view: &CockpitView) -> i32 {
    view.hand
        .iter()
        .flat_map(|d| usable(view, d.value).map(|slot| placement(w, view, d.id, slot, 0)))
        .max()
        .unwrap_or(LOSS)
}

/// Reroll the dice that have no decent placement.
fn reroll_choice(w: &Weights, view: &CockpitView) -> Action {
    let dice = view
        .hand
        .iter()
        .filter(|d| die_value(w, view, d.id) < 0)
        .map(|d| d.id)
        .collect();
    Action::SubmitReroll { dice }
}

fn is_control(station: StationKind) -> bool {
    matches!(station, StationKind::Attitude | StationKind::Thrust)
}

/// `seat`'s empty, unblocked Attitude and Thrust slots.
fn open_controls(view: &CockpitView, seat: Seat) -> Vec<SlotId> {
    view.panel
        .slots
        .iter()
        .filter(|s| {
            is_control(s.id.station) && s.seat.allows(seat) && !s.blocked && s.occupant.is_none()
        })
        .map(|s| s.id)
        .collect()
}

/// The partner's value on a two-slot station, if placed.
fn partner_on(view: &CockpitView, station: StationKind) -> Option<u8> {
    view.panel
        .station(station)
        .filter_map(|s| s.occupant)
        .find(|p| p.seat != view.me)
        .map(|p| p.value)
}

/// Dice the partner still has (or will draw) beyond those their open controls need, counting
/// `station`'s control as free for this die.
fn partner_draws(view: &CockpitView, free: Option<StationKind>) -> u32 {
    let needed = open_controls(view, view.me.partner())
        .iter()
        .filter(|s| Some(s.station) != free)
        .count();
    u32::try_from(available_partner_dice(view).saturating_sub(needed)).unwrap_or(0)
}

fn available_partner_dice(view: &CockpitView) -> usize {
    (view.partner_dice + usize::from(view.partner_reserve))
        .saturating_sub(usize::from(view.modules.engine_out))
}

/// Rounds before the final one (this one included, unless it is the final).
fn rounds_left(view: &CockpitView) -> usize {
    view.descent.ground().saturating_sub(view.descent.current)
}

/// Rounds still to play, this one and the final included.
fn rounds_to_go(view: &CockpitView) -> usize {
    rounds_left(view) + 1
}

fn to_i32(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

fn placement(w: &Weights, view: &CockpitView, id: DieId, slot: SlotId, focus: i8) -> i32 {
    let Some(die) = die(view, id) else {
        return LOSS;
    };
    let Ok(value) = focused(die.value, focus, view.focus_tokens) else {
        return LOSS;
    };
    let spend = -4 * i32::from(focus.unsigned_abs());
    let mut next = after(view, slot, value);
    next.hand.retain(|d| d.id != id);
    next.focus_tokens = next.focus_tokens.saturating_sub(focus.unsigned_abs());
    let first = match slot.station {
        StationKind::Attitude | StationKind::Thrust => w.controls_first,
        // The partner has the best chance to match a rung opened early.
        StationKind::IcyRung
            if view
                .panel
                .slot(slot.rung_partner())
                .is_some_and(|s| s.occupant.is_none()) =>
        {
            w.rung_first * to_i32(view.partner_dice) / 4
        }
        _ => 0,
    };
    first + spend + effect(w, view, slot, value) + rest(w, &next)
}

/// The view once `value` is on `slot`, with the effects that matter for the rest of the hand.
fn after(view: &CockpitView, slot: SlotId, value: u8) -> CockpitView {
    let mut next = view.clone();
    let me = view.me;
    let mut lit = false;
    if let Some(target) = next.panel.slots.iter_mut().find(|s| s.id == slot) {
        target.occupant = Some(Placed::new(me, value));
        lit = !target.deployed
            && matches!(
                slot.station,
                StationKind::Gear | StationKind::Flaps | StationKind::Brakes
            );
        target.deployed |= lit;
    }
    if view.disabled(slot) {
        return next;
    }
    match slot.station {
        StationKind::Gear if lit => next.low = next.low.saturating_add(1),
        StationKind::Flaps if lit => next.high = next.high.saturating_add(1),
        StationKind::Brakes if lit => next.brake_rating = value,
        StationKind::Comms => {
            let target = view.route.current + usize::from(comms_reach(value));
            if let Some(segment) = next.route.segments.get_mut(target) {
                segment.traffic = segment.traffic.saturating_sub(1);
            }
        }
        StationKind::Focus if next.focus_tokens < view.focus_capacity() => {
            next.focus_tokens += 1;
        }
        StationKind::Fuel => {
            if let Some(fuel) = &mut next.modules.fuel {
                fuel.fed = true;
                fuel.level = fuel.level.saturating_sub(i16::from(value));
            }
        }
        StationKind::IcyRung => complete_rung(&mut next, slot),
        StationKind::Attitude => {
            if let Some(partner) = partner_on(view, StationKind::Attitude) {
                let (cpt, fo) = seats(me, value, partner);
                let tilt = i16::from(view.tilt) + tilt_change(view, cpt, fo);
                next.tilt = i8::try_from(tilt).unwrap_or(next.tilt);
            }
        }
        StationKind::Thrust => {
            if let Some(partner) = partner_on(view, StationKind::Thrust)
                && !view.descent.is_final()
            {
                let (cpt, fo) = seats(me, value, partner);
                let steps = usize::from(advance(view, cpt, fo));
                next.route.current = (view.route.current + steps).min(view.route.runway());
            }
        }
        _ => {}
    }
    next
}

/// An icy rung whose other slot holds a die that counts completes.
fn complete_rung(view: &mut CockpitView, slot: SlotId) {
    let pair = slot.rung_partner();
    if view
        .panel
        .slot(pair)
        .is_none_or(|s| !s.occupant.is_some_and(|p| p.live))
    {
        return;
    }
    for target in &mut view.panel.slots {
        if target.id == slot || target.id == pair {
            target.deployed = true;
        }
    }
    if let Some(ladder) = &mut view.modules.icy {
        view.brake_rating = ladder.complete(slot.rung());
    }
}

/// `mine` and the partner's value as (Captain, First Officer).
const fn seats(me: Seat, mine: u8, partner: u8) -> (u8, u8) {
    match me {
        Seat::Captain => (mine, partner),
        Seat::FirstOfficer => (partner, mine),
    }
}

/// Training: one die goes on the Training slot, the token acts like a die on `token_slot`.
/// Taking every token is a landing condition, so training is worth something by itself.
fn train(w: &Weights, view: &CockpitView, id: DieId, token_slot: SlotId) -> i32 {
    let Some(token) = view
        .modules
        .trainee
        .as_ref()
        .and_then(|t| t.next_for(view.me))
    else {
        return LOSS;
    };
    let mut next = after(view, token_slot, token);
    next.hand.retain(|d| d.id != id);
    30 + effect(w, view, token_slot, token) + rest(w, &next)
}

/// The best use of the hand: the open controls must get dice (or reserve dice to come); every
/// other die goes to one of its best other slots.
fn rest(w: &Weights, view: &CockpitView) -> i32 {
    let dice: Vec<u8> = view.hand.iter().map(|d| d.value).collect();
    let controls = open_controls(view, view.me);
    let spares: Vec<Spare> = dice.iter().map(|v| spare(w, view, *v)).collect();
    if view.modules.engine_out {
        let mut best = if view.reserve > 0 {
            assign(w, view, &dice, &spares, &controls, view.reserve - 1)
        } else {
            2 * LOSS
        };
        for i in 0..dice.len() {
            best = best.max(assign(
                w,
                view,
                &without(&dice, i),
                &without(&spares, i),
                &controls,
                view.reserve,
            ));
        }
        return best;
    }
    assign(w, view, &dice, &spares, &controls, view.reserve)
}

/// A die's best few slots other than the controls, with their scores.
type Spare = Vec<(SlotId, i32)>;

/// How many slots a leftover die considers.
const CANDIDATES: usize = 3;

fn spare(w: &Weights, view: &CockpitView, value: u8) -> Spare {
    let mut options: Spare = usable(view, value)
        .filter(|s| !is_control(s.station))
        .map(|s| (s, effect(w, view, s, value)))
        .filter(|(_, score)| *score > WASTED)
        .collect();
    options.sort_unstable_by_key(|(_, score)| std::cmp::Reverse(*score));
    options.truncate(CANDIDATES);
    options
}

/// The best scores of leftover dice on distinct slots (a die may also be wasted).
fn distinct(spares: &[Spare], used: &mut Vec<SlotId>) -> i32 {
    let Some((first, others)) = spares.split_first() else {
        return 0;
    };
    let mut best = WASTED + distinct(others, used);
    for (slot, score) in first {
        if used.contains(slot) {
            continue;
        }
        used.push(*slot);
        best = best.max(score + distinct(others, used));
        used.pop();
    }
    best
}

fn without<T: Clone>(items: &[T], skip: usize) -> Vec<T> {
    items
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != skip)
        .map(|(_, x)| x.clone())
        .collect()
}

/// The best way to fill `controls` from `dice` (and `reserve` dice of unknown value), the
/// leftover dice scoring their `spares`.
fn assign(
    w: &Weights,
    view: &CockpitView,
    dice: &[u8],
    spares: &[Spare],
    controls: &[SlotId],
    reserve: u8,
) -> i32 {
    let Some((slot, others)) = controls.split_first() else {
        return distinct(spares, &mut Vec::new());
    };
    // Nothing left for a control: the round is lost.
    let mut best = 2 * LOSS;
    for (i, value) in dice.iter().enumerate() {
        let total = effect(w, view, *slot, *value)
            + assign(
                w,
                view,
                &without(dice, i),
                &without(spares, i),
                others,
                reserve,
            );
        best = best.max(total);
    }
    if reserve > 0 {
        let average = (MIN_FACE..=MAX_FACE)
            .map(|face| effect(w, view, *slot, face).max(WORST_FACE))
            .sum::<i32>()
            / 6;
        best = best.max(average + assign(w, view, dice, spares, others, reserve - 1));
    }
    best
}

/// The expected best of `draws` faces drawn at random, each face worth `values[face]`.
fn expected_best(mut values: Vec<i32>, draws: u32) -> i32 {
    values.sort_unstable_by(|a, b| b.cmp(a));
    let total = FACES.pow(draws);
    let sum: i64 = (0..)
        .zip(&values)
        .map(|(rank, value): (i64, &i32)| {
            let weight = (FACES - rank).pow(draws) - (FACES - rank - 1).max(0).pow(draws);
            i64::from(*value) * weight
        })
        .sum();
    i32::try_from(sum / total.max(1)).unwrap_or(LOSS)
}

/// The chance in `draws` random dice that one shows `value` or is within Focus reach of it,
/// as (hits, out of).
fn chance(view: &CockpitView, value: u8, draws: u32) -> (i64, i64) {
    let reach = view.focus_tokens.min(1);
    let faces = (MIN_FACE..=MAX_FACE)
        .filter(|f| f.abs_diff(value) <= reach)
        .count();
    let faces = i64::try_from(faces).unwrap_or(1);
    let total = FACES.pow(draws);
    (total - (FACES - faces).pow(draws), total)
}

/// The value of `value` landing on `slot`.
fn effect(w: &Weights, view: &CockpitView, slot: SlotId, value: u8) -> i32 {
    let base = station_effect(w, view, slot, value);
    if is_control(slot.station) {
        return base;
    }
    // With few spare dice left for what landing needs, duties gain and extras lose.
    let over = (pressure(view) - w.free_pressure).max(0) * w.pressure_scale / 100;
    // Duties: what landing needs (a light still off, a rung, traffic, the tank).
    let duty = base > 0
        && matches!(
            slot.station,
            StationKind::Gear
                | StationKind::Flaps
                | StationKind::IcyRung
                | StationKind::Comms
                | StationKind::Fuel
        );
    if duty {
        base + over / 2
    } else {
        base - over / 2
    }
}

/// What landing still needs from my spare dice (my lights still off, my halves of the icy
/// rungs left, my share of the traffic), per spare die still to come, in percent.
fn pressure(view: &CockpitView) -> i32 {
    let me = view.me;
    let lights = view
        .panel
        .slots
        .iter()
        .filter(|s| {
            matches!(s.id.station, StationKind::Gear | StationKind::Flaps)
                && s.seat.allows(me)
                && !s.blocked
                && !s.deployed
        })
        .count();
    let rungs = view
        .modules
        .icy
        .as_ref()
        .map_or(0, |l| l.rungs.len().saturating_sub(l.completed));
    let traffic: usize = view
        .route
        .segments
        .iter()
        .skip(view.route.current)
        .map(|s| usize::from(s.traffic))
        .sum();
    let duties = lights + rungs + traffic.div_ceil(2);
    let now = view
        .hand
        .len()
        .saturating_sub(open_controls(view, me).len());
    let capacity = now + 2 * rounds_left(view);
    to_i32(100 * duties / capacity.max(1))
}

fn station_effect(w: &Weights, view: &CockpitView, slot: SlotId, value: u8) -> i32 {
    if view.disabled(slot) && slot.station != StationKind::Fault {
        return match slot.station {
            // A disabled control still counts for the mandatory check.
            StationKind::Attitude | StationKind::Thrust => control(w, view, slot, value),
            _ => WASTED,
        };
    }
    match slot.station {
        StationKind::Attitude | StationKind::Thrust => control(w, view, slot, value),
        StationKind::Comms => comms(w, view, value),
        StationKind::Gear | StationKind::Flaps | StationKind::Brakes => light(w, view, slot),
        StationKind::Focus => {
            let capacity = view.focus_capacity();
            // A token or two keeps options open; more rarely gets spent.
            if view.focus_tokens >= capacity {
                -8
            } else if view.descent.is_final() {
                2
            } else {
                w.focus - w.focus_drop * i32::from(view.focus_tokens)
            }
        }
        StationKind::Fuel => fuel(w, view, value),
        StationKind::Training => 0,
        StationKind::IcyRung => icy(w, view, slot, value),
        StationKind::Fault => {
            if FaultId::of_slot(slot).is_some() {
                35
            } else {
                0
            }
        }
    }
}

fn light(w: &Weights, view: &CockpitView, slot: SlotId) -> i32 {
    let deployed = view.panel.slot(slot).is_some_and(|s| s.deployed);
    if deployed {
        return -10;
    }
    match slot.station {
        // Brakes matter for the final speed; more so late.
        StationKind::Brakes => 18 + 4 * to_i32(view.descent.current),
        station => {
            // Gear and Flaps must all be down to land: more urgent as rounds run out. Gear
            // raises the low drag threshold and slows the plane, so it waits longer.
            let needed = view
                .panel
                .station(station)
                .filter(|s| !s.blocked && !s.deployed)
                .count();
            let rounds = to_i32(rounds_to_go(view));
            let urgency = w.light_urgency * to_i32(needed) / rounds;
            if view.descent.is_final() {
                return w.last_chance;
            }
            let base = if station == StationKind::Gear {
                w.gear + urgency.min(80)
            } else {
                w.flaps + urgency.min(60) / 2
            };
            base - drag_cost(w, view, station)
        }
    }
}

/// What raising a drag threshold costs while the plane still has far to go: Flaps raise the
/// high threshold (fewer double moves), Gear the low one (more speed needed to move at all).
fn drag_cost(w: &Weights, view: &CockpitView, station: StationKind) -> i32 {
    if view.descent.is_final() {
        return 0;
    }
    let remaining = view.route.runway().saturating_sub(view.route.current);
    let moves =
        rounds_left(view).saturating_sub(usize::from(view.panel.filled(StationKind::Thrust)));
    if remaining == 0 || moves == 0 {
        return 0;
    }
    match station {
        StationKind::Flaps => {
            let doubles = to_i32(remaining.saturating_sub(moves));
            let over = i32::from(view.high.saturating_add(1).saturating_sub(9));
            w.drag_flaps * doubles * over
        }
        StationKind::Gear => {
            let over = i32::from(view.low.saturating_add(1).saturating_sub(5));
            let busy = if remaining >= moves {
                w.drag_gear
            } else {
                w.drag_gear / 2
            };
            busy * over
        }
        _ => 0,
    }
}

/// The Icy Brake ladder: completing a rung is a landing condition. Opening one is worth it when
/// the partner is likely to hold the matching die.
fn icy(w: &Weights, view: &CockpitView, slot: SlotId, value: u8) -> i32 {
    let Some(ladder) = &view.modules.icy else {
        return 0;
    };
    let left = ladder.rungs.len().saturating_sub(ladder.completed);
    let last = if view.descent.is_final() { 150 } else { 0 };
    let worth = w.rung_base + w.rung_urgency * to_i32(left) / to_i32(rounds_to_go(view)) + last;
    if view
        .panel
        .slot(slot.rung_partner())
        .is_some_and(|s| s.occupant.is_some())
    {
        return worth + 20;
    }
    // Any of the partner's dice can take the rung while the others fill their controls.
    let spare = partner_draws(view, None);
    let draws = if spare > 0 {
        u32::try_from(available_partner_dice(view)).unwrap_or(0)
    } else {
        spare
    };
    if draws == 0 {
        return WASTED;
    }
    let (hits, total) = chance(view, value, draws);
    let expected = (i64::from(worth) * hits + i64::from(WASTED) * (total - hits)) / total;
    i32::try_from(expected).unwrap_or(WASTED)
}

/// Fuel spent is worth more when the tank runs low.
fn fuel_unit(w: &Weights, view: &CockpitView, level: i16) -> i32 {
    let rounds = i16::try_from(rounds_to_go(view)).unwrap_or(i16::MAX);
    if level < 3 * rounds + view.tuning.fuel_penalty {
        w.fuel_tight
    } else {
        w.fuel_loose
    }
}

fn fuel(w: &Weights, view: &CockpitView, value: u8) -> i32 {
    let Some(fuel) = &view.modules.fuel else {
        return 0;
    };
    if fuel.level - i16::from(value) < 0 {
        return LOSS;
    }
    if fuel.fed {
        return -10;
    }
    // Feeding avoids the end-of-round penalty; small values burn less. Unfed, the tank may not
    // last the rounds still to come even if they are fed small dice.
    let penalty = view.tuning.fuel_penalty;
    let saved = i32::from(penalty - i16::from(value));
    let later = i16::try_from(rounds_to_go(view)).unwrap_or(i16::MAX) - 1;
    let critical = if fuel.level - penalty <= 2 * later {
        w.fuel_critical
    } else {
        0
    };
    10 + critical + fuel_unit(w, view, fuel.level) * saved
}

/// Comms: clearing traffic, most of all where it holds the plane back (it cannot leave a
/// segment with traffic).
fn comms(w: &Weights, view: &CockpitView, value: u8) -> i32 {
    let ahead = usize::from(comms_reach(value));
    let target = view.route.current + ahead;
    match view.route.segments.get(target) {
        // Landing needs every traffic token cleared.
        Some(segment) if segment.traffic > 0 && view.descent.is_final() => w.last_chance,
        Some(segment) if segment.traffic > 0 => {
            let urgency = match ahead {
                // Engine Out moves the plane on at the end of the round, traffic or not.
                0 if view.modules.engine_out => 300,
                1 if view.modules.engine_out => 150,
                2 if view.modules.engine_out => 60,
                0 => w.blocking_traffic,
                1 => 40,
                2 => 20,
                _ => 5,
            };
            w.clear_traffic + urgency
        }
        _ => -12,
    }
}

/// Attitude or Thrust: the pair's result if the partner's die is down, else the expected result
/// of the partner playing the best of their dice.
fn control(w: &Weights, view: &CockpitView, slot: SlotId, value: u8) -> i32 {
    let station = slot.station;
    if let Some(partner) = partner_on(view, station) {
        return pair(w, view, station, value, partner) + 40;
    }
    let reach = view.focus_tokens.min(1);
    let faces: Vec<i32> = (MIN_FACE..=MAX_FACE)
        .map(|face| {
            let low = face.saturating_sub(reach).max(MIN_FACE);
            let high = face.saturating_add(reach).min(MAX_FACE);
            (low..=high)
                .map(|f| pair(w, view, station, value, f) - 4 * i32::from(f.abs_diff(face)))
                .max()
                .unwrap_or(LOSS)
                .max(WORST_FACE)
        })
        .collect();
    expected_best(faces, partner_draws(view, Some(station)).max(1)) + 40
}

/// The result of the pair `mine` + `partner` on `station`.
fn pair(w: &Weights, view: &CockpitView, station: StationKind, mine: u8, partner: u8) -> i32 {
    let (cpt, fo) = seats(view.me, mine, partner);
    match station {
        StationKind::Attitude => attitude(w, view, cpt, fo),
        _ => thrust(w, view, cpt, fo),
    }
}

/// How much an Attitude pair changes the tilt.
fn tilt_change(_view: &CockpitView, cpt: u8, fo: u8) -> i16 {
    glide_path_rules::tilt_change(cpt, fo)
}

fn attitude(w: &Weights, view: &CockpitView, cpt: u8, fo: u8) -> i32 {
    let tilt = i16::from(view.tilt) + tilt_change(view, cpt, fo);
    if tilt.abs() > i16::from(view.tuning.max_tilt) {
        return LOSS;
    }
    if view.descent.is_final() {
        // Landing needs the plane level.
        return if tilt == 0 { 120 } else { -w.rough_landing };
    }
    let mut score = 40 - w.tilt * i32::from(tilt.abs());
    // The heading window of the segment the plane will leave.
    if let Some(heading) = view.route.here().and_then(|s| s.heading.as_ref())
        && !heading.iter().any(|h| i16::from(*h) == tilt)
    {
        // Engine Out leaves the segment at the end of the round, heading or not.
        score -= if view.modules.engine_out {
            400
        } else {
            w.heading_miss
        };
    }
    score
}

/// A leaking tank burns the Thrust dice's difference plus one.
fn leak(w: &Weights, view: &CockpitView, cpt: u8, fo: u8) -> i32 {
    let Some(fuel) = view.modules.fuel.as_ref().filter(|f| f.leak) else {
        return 0;
    };
    let burn = leak_burn(cpt, fo);
    if fuel.level - burn < 0 {
        return LOSS;
    }
    -fuel_unit(w, view, fuel.level) * i32::from(burn)
}

fn thrust(w: &Weights, view: &CockpitView, cpt: u8, fo: u8) -> i32 {
    let leak = leak(w, view, cpt, fo);
    if leak <= LOSS {
        return LOSS;
    }
    let speed = speed(view, cpt, fo);
    if view.descent.is_final() {
        // An icy ladder must be finished to land, so count on its final rating.
        let rating = view.modules.icy.as_ref().map_or(view.brake_rating, |icy| {
            icy.final_rating.max(view.brake_rating).saturating_sub(1)
        });
        return leak
            + if speed <= rating {
                100
            } else {
                -w.rough_landing - 10 * i32::from(speed - rating)
            };
    }
    let advance = advance(view, cpt, fo);
    if !safe_advance(view, advance) {
        return LOSS;
    }
    let remaining = view.route.runway().saturating_sub(view.route.current);
    let rounds = rounds_left(view).max(1);
    let after = remaining.saturating_sub(usize::from(advance));
    // Each later round can advance at most 2, and only 1 once no pair can beat the high
    // threshold.
    let fastest = 2 * i16::from(MAX_FACE) + i16::from(view.modules.wind_modifier());
    let most = if i16::from(view.high) >= fastest {
        1
    } else {
        2
    };
    if after > most * (rounds - 1) {
        return -300 + leak;
    }
    // Falling behind is worse than running ahead: traffic may hold the plane later.
    let pace = remaining.div_ceil(rounds);
    let doubles = remaining.saturating_sub(rounds);
    let advance = usize::from(advance);
    let behind = to_i32(pace.saturating_sub(advance));
    let ahead = to_i32(advance.saturating_sub(pace));
    let double = if advance == 2 && doubles > 0 {
        w.double_now
    } else {
        0
    };
    30 - w.behind * behind - w.ahead * ahead + double + leak
}

/// The speed of a Thrust pair, with the wind.
fn speed(view: &CockpitView, cpt: u8, fo: u8) -> u8 {
    thrust_speed(cpt, fo, view.modules.wind_modifier())
}

/// Segments a Thrust pair advances the plane.
fn advance(view: &CockpitView, cpt: u8, fo: u8) -> u8 {
    speed_to_advance(speed(view, cpt, fo), view.low, view.high)
}

/// Whether advancing `steps` from here breaks no rule (rules §5.2).
fn safe_advance(view: &CockpitView, steps: u8) -> bool {
    view.route.check_advance(steps, view.tilt).is_ok()
}

/// How much an ability improves the best placement.
fn ability(w: &Weights, view: &CockpitView, using: AbilityUse) -> i32 {
    let before = best_placement(w, view);
    match using {
        AbilityUse::Adaptation { die } => {
            let mut turned = view.clone();
            if let Some(target) = turned.hand.iter_mut().find(|d| d.id == die) {
                *target = target.flipped();
            }

            best_placement(w, &turned) - before - 5
        }
        AbilityUse::Anticipation { die } | AbilityUse::WorkingTogether { die } => {
            if die_value(w, view, die) < 0 { 5 } else { -20 }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glide_path_rules::{Catalogue, GlidePath, Window};
    use tabletop_core::Engine;

    #[test]
    fn traffic_die_scores_the_actual_opposite_control_die() -> Result<(), String> {
        let catalogue =
            Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
                .map_err(|e| e.to_string())?;
        let scenario = catalogue.scenario("S00").map_err(|e| e.to_string())?;
        let (engine, _) = Engine::<GlidePath>::new(scenario, 1).map_err(|e| e.to_string())?;
        let mut view = engine.view(Seat::FirstOfficer);
        let captain_slot = SlotId::new(StationKind::Attitude, 0);
        let officer_slot = SlotId::new(StationKind::Attitude, 1);
        view.panel
            .slots
            .iter_mut()
            .find(|s| s.id == officer_slot)
            .ok_or("missing Attitude slot")?
            .occupant = Some(Placed::new(Seat::FirstOfficer, 6));
        let action = Action::PlaceTraffic {
            slot: captain_slot,
            focus: 0,
        };
        view.phase = Phase::Window {
            window: Window::Synchronisation {
                by: Seat::Captain,
                value: 1,
            },
            waiting: vec![Seat::FirstOfficer],
        };
        let bad = score(&Weights::default(), &view, &action);
        view.phase = Phase::Window {
            window: Window::Synchronisation {
                by: Seat::Captain,
                value: 6,
            },
            waiting: vec![Seat::FirstOfficer],
        };
        let level = score(&Weights::default(), &view, &action);
        assert!(level > bad);
        Ok(())
    }

    #[test]
    fn icy_partner_draws_account_for_engine_out() -> Result<(), String> {
        let catalogue =
            Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
                .map_err(|e| e.to_string())?;
        let scenario = catalogue.scenario("S08").map_err(|e| e.to_string())?;
        let (engine, _) = Engine::<GlidePath>::new(scenario, 1).map_err(|e| e.to_string())?;
        let mut engine_out = engine.view(Seat::Captain);
        for slot in engine_out
            .panel
            .slots
            .iter_mut()
            .filter(|slot| is_control(slot.id.station) && slot.seat.allows(Seat::FirstOfficer))
        {
            slot.occupant = Some(Placed::new(Seat::FirstOfficer, 3));
        }
        engine_out.modules.engine_out = true;
        engine_out.partner_dice = 2;
        engine_out.partner_reserve = 0;
        let rung = SlotId::new(StationKind::IcyRung, 0);
        let with_engine_out = icy(&Weights::default(), &engine_out, rung, 2);

        let mut equivalent = engine_out.clone();
        equivalent.modules.engine_out = false;
        equivalent.partner_dice = 1;
        let without_reduction = icy(&Weights::default(), &equivalent, rung, 2);
        assert_eq!(with_engine_out, without_reduction);
        Ok(())
    }

    #[test]
    fn invalid_focus_on_traffic_is_scored_as_loss() -> Result<(), String> {
        let catalogue =
            Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
                .map_err(|e| e.to_string())?;
        let scenario = catalogue.scenario("S00").map_err(|e| e.to_string())?;
        let (engine, _) = Engine::<GlidePath>::new(scenario, 1).map_err(|e| e.to_string())?;
        let mut view = engine.view(Seat::FirstOfficer);
        view.focus_tokens = 0;
        let slot = SlotId::new(StationKind::Attitude, 0);
        view.phase = Phase::Window {
            window: Window::Synchronisation {
                by: Seat::Captain,
                value: 2,
            },
            waiting: vec![Seat::FirstOfficer],
        };
        assert_eq!(
            score(
                &Weights::default(),
                &view,
                &Action::PlaceTraffic { slot, focus: 1 }
            ),
            LOSS
        );
        Ok(())
    }
}
