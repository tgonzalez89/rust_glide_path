# Glide Path — Rules & Component Specification

> An original two-player cooperative dice-placement game about landing an airliner.
> It is *inspired by* the genre of cooperative cockpit games, but all names, numbers, routes,
> scenarios and abilities here are our own. Values marked **(tunable)** are balance parameters
> that should live in data/config, not be hard-coded.

This document is the reference for the **rules engine**. It describes *what exists* and *how it
relates*, not how anything looks. Visual layout and art are up to each front end.

---

## 1. Overview

- 2 players, fully cooperative: they win or lose together.
- Seats: **Captain** (colour: blue) and **First Officer** (colour: orange), abbreviated **CPT** / **FO**.
- A game lasts one round per step of the **Descent Profile** (normally 7).
- Each round, both players secretly roll their dice, then alternate placing one die at a time on
  **stations** of the shared **Cockpit Panel**. Placing a die triggers that station's effect.
- **Communication rule:** players may talk freely during the Briefing (before rolling), but must
  not talk about dice from the moment they roll until the end of the round. This is an honour
  rule; Radio Silence (§8.12) removes the Briefing entirely.

### 1.1 Glossary

| Term | Meaning |
|---|---|
| **Seat** | CPT or FO. Determines dice colour and which slots a player may use. |
| **Die** | A d6 owned by one seat. Unplaced dice are hidden from the partner. |
| **Station** | A group of related slots on the panel with a shared effect (e.g. Thrust). |
| **Slot** | A single place that holds one die (or die-substitute). Has a *seat restriction* and a *value restriction*. |
| **Approach Route** | Ordered list of **segments** from the start to the **runway**. Measures horizontal progress. |
| **Segment** | One position on the route. May hold traffic and carry effects. |
| **Current Segment** | Where the plane is now (index into the route). |
| **Descent Profile** | Ordered list of **altitude steps**. One step per round. Measures vertical progress / time. |
| **Current Step** | The altitude step for the current round. |
| **Tilt** | Signed integer: the plane's roll. 0 = level. Negative = toward CPT, positive = toward FO. |
| **Speed** | Sum of the two Thrust dice (plus modifiers) in a round. |
| **Drag Thresholds** | Two integers (`low`, `high`) that turn Speed into route advancement. |
| **Brake Rating** | Integer; the final-round Speed must not exceed it. |
| **Traffic** | Tokens on route segments representing other aircraft that block progress. |
| **Focus token** | Shared resource: spend to change a die's value by ±1 when placing it. |
| **Retry token** | Shared resource: spend to let both players reroll unplaced dice. |
| **Module** | Optional rule package activated by a scenario (fuel, trainee, wind, …). |
| **Scenario** | A full game setup: route + descent profile + modules + abilities count + extra setup. |

---

## 2. Components (conceptual)

Everything the engine must model, where each thing may be placed, and how many there are.

### 2.1 Core components

| Component | Qty | Possible locations | Notes |
|---|---|---|---|
| CPT die (blue d6) | 4 | CPT hand (hidden) → any slot allowed to CPT → returned at end of round | |
| FO die (orange d6) | 4 | FO hand (hidden) → any slot allowed to FO → returned at end of round | |
| Traffic die (neutral d6) | 1 | rolled only, never stays on the panel (except via abilities) | Faces 2, 3, 3, 4, 4, 5. |
| Traffic token | 12 | supply ↔ route segments | Limited supply. If supply is empty, no more traffic is added. |
| Focus token | 3 | supply ↔ Focus Bank (max 3 on the panel) | Shared by both players. |
| Retry token | 3 | descent-profile steps → Retry Bank → supply; supply → Retry Bank (Mastery) | |
| Tilt indicator | 1 | integer `tilt` | Starts at 0. |
| Low Drag marker | 1 | integer `low` | Starts at 5 **(tunable)**. |
| High Drag marker | 1 | integer `high` | Starts at 8 **(tunable)**. |
| Brake marker | 1 | integer `brake_rating` | Starts at 0. |
| Status lights | 3 Gear + 4 Flaps + 3 Brakes | per slot: `deployed: bool` | Persist across rounds. Brakes reuse this for ordering. |
| Route | 1 per game | — | Chosen by scenario. |
| Descent profile | 1 per game | — | Chosen by scenario. |

### 2.2 Module components

| Component | Module | Qty | Possible locations |
|---|---|---|---|
| Fuel gauge (integer) | Fuel / Fuel Leak | 1 | Starts at 20 **(tunable)**; loss below 0 (X). |
| Fuel slot | Fuel | 1 | Panel; either seat, any value. |
| Trainee board | Trainee | 1 | Row of 6 token positions, plus 1 CPT training slot and 1 FO training slot at the ends. |
| Trainee tokens (values 1–6) | Trainee | 6 | Trainee board → taken by a player → placed on a slot as a die-substitute → discarded at end of round. |
| Blocker marker | various | ≥ 6 | Placed on a slot to make it unusable (e.g. disabled Fuel slot, stuck gear, dead engines). |
| Wind ring (integer position) | Wind | 1 | Ring of 20 positions; starts at +3, or −3 when reversed. |
| Icy Brake ladder | Icy Runway | 1 | Replaces the Brakes station: 4 rungs × 2 slots. |
| Fault tokens | System Faults | 6 | Hidden on the Fault board → revealed (active) → cleared. |
| Round timer | Timer | 1 | 60 s per round **(tunable)**. |

---

## 3. The Cockpit Panel

Each **slot** has:

- `seat`: `Cpt`, `Fo`, or `Either`.
- `allowed_values`: a set of die values (`{1..6}` if unrestricted).
- `occupant`: `None` or a placed die/die-substitute (this round only).
- Optional persistent state (e.g. `deployed` light).

A die may be placed in a slot only if: the slot is empty **and** not blocked/disabled, the seat
matches, the (possibly Focus-modified) value is allowed, and the station's own ordering rule is met.

### 3.1 Stations

| Station | Slots | Seat | Values | Mandatory | Effect summary |
|---|---|---|---|---|---|
| **Attitude** | 2 (one per seat) | CPT / FO | any | **Yes** | When both are filled, tilt changes. |
| **Thrust** | 2 (one per seat) | CPT / FO | any | **Yes** | When both are filled, compute Speed → advance route. |
| **Comms** | 3 (1 CPT, 2 FO) | CPT / FO | any | No | Remove one traffic token at distance (value − 1). |
| **Gear** | 3 | CPT only | `{1,2}`, `{3,4}`, `{5,6}` | No | Deploy a gear leg; `low += 1`. Any order. |
| **Flaps** | 4 | FO only | `{1,2}`, `{2,3}`, `{3,4}`, `{5,6}` **(tunable)** | No | Deploy a flap stage; `high += 1`. Strict order. |
| **Brakes** | 3 | CPT only | `{2}`, `{4}`, `{6}` | No | Deploy a brake; `brake_rating = slot value`. Strict order. |
| **Focus** | 3 | Either | any | No | Gain 1 Focus token (if fewer than 3 on the panel). |

Module stations (only when the module is active): **Fuel** (1 slot, Either, any value),
**Training** (2 slots: CPT and FO, any value), **Icy Brakes** (replaces Brakes), **Fault tokens**
(act as temporary slots; see §8.9).

### 3.2 Station effects in detail

**Attitude.** Resolve when the second die is placed. If the dice are equal, nothing happens.
Otherwise `tilt` moves by `|cpt − fo|` toward the seat that played the higher die
(CPT higher → `tilt -= diff`; FO higher → `tilt += diff`). Tilt is never reset between rounds.
If `|tilt| > 2` **(tunable: max_tilt)** → **immediate loss (Stall)**.

**Thrust.** Resolve when the second die is placed. `speed = cpt + fo + modifiers` (e.g. wind).
- Normal round: `speed < low` → advance 0; `low ≤ speed ≤ high` → advance 1; `speed > high` → advance 2.
- Final round (see §5.4): the plane does not advance. Record `final_speed = speed` for the
  win check instead.

**Comms.** Resolve immediately. Target segment = `current + (value − 1)`. If it holds traffic,
remove 1 token (return to supply). If the target is beyond the runway or holds no traffic, no effect.

**Gear.** If the slot's light is not yet deployed: deploy it and `low += 1`. A die on an already
deployed slot is legal but has no effect. With all 3 legs deployed, `low = 8`.

**Flaps.** Must be played in order: a die may only go on flap slot *n* if slot *n − 1* is already
deployed (or *n* = 1). If the slot is not deployed: deploy it and `high += 1`. Re-using deployed
slots is legal but has no effect. All 4 deployed → `high = 12`.

**Brakes.** Strictly ordered, like Flaps: slot *n* requires slot *n − 1* deployed. Deploying sets
`brake_rating` to the slot's value (2 → 4 → 6). Brakes only matter in the final round.

**Focus.** Gain 1 Focus token if there are fewer than 3 on the panel; otherwise no effect
(placing is still legal — it is a valid way to "discard" a die).

There are physically only three Focus tokens and three Retry tokens. Scenario tuning may
reduce either supply, but cannot raise these limits. Profile validation rejects more than
three Retry-marked altitude steps, including profiles not used by any scenario.

### 3.3 Focus tokens (die modification)

When placing a die, the player may spend any number of Focus tokens; each changes the die's value
by +1 or −1. The result must stay within 1–6 (no wrap-around). Tokens are shared by both players
and persist across rounds. The *modified* value is what is checked against the slot and resolved.

### 3.4 Retry tokens

At setup, place one Retry token on each marked altitude step and leave the rest in the general
supply. A profile may have at most three such steps. At the start of a round, move the token on
the current step, if any, to the Retry Bank. During Placement, the active player may spend a
banked token (before placing), returning it to the supply. Then **each** player may reroll any
subset of their unplaced dice, once. Both players submit their reroll choice before play continues.

---

## 4. Approach Route and Descent Profile

### 4.1 Approach Route

An ordered list of segments, index `0` (start) to `len − 1` (runway). The plane starts at `0`.
Each segment has:

| Field | Type | Meaning |
|---|---|---|
| `traffic` | u8 | Traffic tokens placed here at setup. |
| `traffic_dice` | u8 | At round start, if this is the current segment, roll the Traffic die this many times (§5.1). |
| `heading` | `Option<set of tilt values>` | If present, the plane may only **leave** this segment while `tilt` is in the set (§5.2). |
| `events` | list | Symbols triggered when this is the current segment: `Fault`, `RadioSilence`. |
| `is_runway` | bool | True only for the last segment. |

`Fault` events require System Faults, and `RadioSilence` events require Radio Silence. Each of
these modules also requires at least one matching event on the route; scenarios with either
side missing are rejected. Traffic dice, traffic and headings are intrinsic route fields.

Traffic placed on the runway segment must also be cleared before landing (it counts as traffic on
the route).

### 4.2 Descent Profile

An ordered list of altitude steps, index `0` (highest) to `len − 1` (ground, final round). Each step:

| Field | Type | Meaning |
|---|---|---|
| `altitude` | u16 | Label only (e.g. 6000 … 0). |
| `first_player` | Seat | Who places first this round. |
| `retry` | bool | A Retry token becomes available when this step is reached. |
| `weather` | set | `Turbulence`, `LowVisibility`, both, or none (§8.10). |
| `is_ground` | bool | True only for the last step. |

---

## 5. Round Structure

Each round has three phases.

### 5.1 Phase 1 — Briefing & Roll

1. **Briefing:** players may discuss strategy (not specific dice). Each player confirms they are
   ready; the round goes on once both have. Skipped if a `RadioSilence` event was triggered at
   the end of the previous round.
2. **Collect Retry:** if the current step has `retry`, add a Retry token to the bank.
3. **Route events** of the current segment, in this order:
   - **Traffic dice:** for each traffic die icon, roll the Traffic die and add one traffic token
     to segment `current + (roll − 1)`, clamped to the runway. Skip if supply is empty. Only the
     *current* segment's icons count; segments flown through earlier do not.
   - **Fault:** reveal one hidden Fault token for each Fault symbol (while any remain).
4. **Roll:** each player rolls their dice secretly (some modules change how many dice are rolled).

### 5.2 Phase 2 — Placement

- Players alternate turns, starting with the current step's `first_player`.
- On a turn, the active player places exactly **one** die (or trainee token) on a legal slot, and
  its effect resolves immediately. Before placing, they may spend Retry and/or Focus tokens.
- If the active player has no dice left but the partner does, the partner keeps taking turns.
- If neither pilot can place a die, eligible pilots may use an available ability or decline.
  If an ability makes a placement possible, play resumes; otherwise the round ends after all
  eligible pilots decline. The Timer can still end the round (§8.8).
- **Mandatory slots** need not be filled first, but must be filled by the end of the round.

**Advancing the route** (triggered by Thrust). Move one segment at a time. For **each** single step:
1. **Heading check:** if the segment being left has a `heading` set and `tilt` is not in it →
   **loss (Off Course)**.
2. **Overshoot:** if the segment being left is the runway → **loss (Overshoot)**.
3. **Collision:** if the segment being left holds traffic → **loss (Collision)**.
4. Move `current += 1`. (Entering a segment that holds traffic is fine.)

With an advance of 2, both steps are checked (the starting and the intermediate segment).
An advance of 0 performs no checks.

### 5.3 Phase 3 — End of Round

In order:
1. **Mandatory check:** if either Attitude or Thrust slot is empty (and not exempt by scenario)
   → **loss (Controls Neglected)**.
2. **Module end-of-round steps** (e.g. unresolved Icy Brake dice returned).
3. **RadioSilence:** if the current segment has `RadioSilence`, flag the next round to skip the Briefing.
4. **Descend:** `step += 1`.
5. Return all dice; discard placed trainee tokens; clear all slot occupants (persistent lights stay).
6. **Arrival check:**
   - runway reached **and** ground step reached → next round is the **Final Round**.
   - ground step reached but runway **not** reached → **loss (Short Landing)**.
   - runway reached early → keep playing (holding pattern; any further advance is an Overshoot).
   - otherwise → next round.
7. **Fuel:** if the Fuel module is active and its slot was empty, burn the end-of-round penalty.
   This also applies in the final round, before checking the landing.

### 5.4 Final Round

Played normally, except Thrust does not advance the plane; it records `final_speed`.
At the end of the round (after the Mandatory check), the crew **wins** if all of the following hold:

| # | Condition |
|---|---|
| W1 | No traffic tokens remain anywhere on the route. |
| W2 | All Gear legs and all Flap stages are deployed (unless the scenario exempts them). |
| W3 | `tilt == 0`. |
| W4 | `final_speed ≤ brake_rating`; with Icy Brakes, speed must be strictly below the marker. |
| W5 | Every active module's win condition holds (e.g. all trainee tokens taken, icy ladder complete, fuel not at X). |

Otherwise → **loss (Rough Landing)**, with the failed conditions reported.

### 5.5 Loss conditions (summary)

| Code | When | Trigger |
|---|---|---|
| `Stall` | immediately | `|tilt| > max_tilt` after Attitude resolves. |
| `Collision` | immediately | Leaving a segment that holds traffic. |
| `Overshoot` | immediately | Leaving the runway segment. |
| `OffCourse` | immediately | Leaving a segment with a heading window while tilt is outside it. |
| `OutOfFuel` | immediately | The Fuel marker reaches X (below 0). |
| `ControlsNeglected` | end of round | Attitude or Thrust not fully filled. |
| `ShortLanding` | end of round | Ground reached before the runway. |
| `RoughLanding` | end of final round | Any of W1–W5 fails. |

---

## 6. Setup

1. Choose a scenario (§9). Load its route, descent profile, modules and ability count.
2. `tilt = 0`, `low = 5`, `high = 8`, `brake_rating = 0`. All lights off. Focus bank empty.
3. Place traffic tokens on route segments according to `traffic` (plus scenario extras).
4. Set `current = 0` and `step = 0` (or as modified, e.g. Late Clearance).
5. Run each active module's setup step.
6. Deal special abilities (§7): pick the number shown on the scenario (randomly or by choice).

---

## 7. Special Abilities

Each scenario lists how many abilities are in play (0–2). Abilities are shared by the crew unless
stated otherwise. Using an ability does not consume a placement.

| # | Name | Timing / limit | Effect |
|---|---|---|---|
| A1 | **Anticipation** | Once per round | Before placing their first die, the first player may reroll one die in hand. |
| A2 | **Adaptation** | Once per game per player | Turn one unplayed die to its opposite face (`7 − value`). |
| A3 | **Mastery** | Automatic | Equal Thrust dice gain one Retry token if one remains in the supply. |
| A4 | **Synchronisation** | Once per round | Once Gear and Flaps each hold a die, the First Officer rolls and places an extra Traffic die on the control panel. |
| A5 | **Working Together** | Once per round | Either pilot offers a die and the partner chooses one; exchange their values and return both dice to their owners. |
| A6 | **Control** | Automatic | Equal Attitude dice gain one Focus token, up to the bank's capacity. |

Synchronisation ignores slot colour, but the Traffic die must obey value, order, occupancy and
blocker restrictions. Focus may adjust it normally. It may fill a mandatory space, but not a
separate module-board space. Disabled spaces cannot be used. If no legal space exists,
discard the extra die. It is not taken from a pilot's hand: it neither uses a placement nor
draws a Low Visibility reserve die or triggers Turbulence. Trainee tokens do not count as dice
for triggering Synchronisation, Mastery or Control.

Working Together can interrupt placement, a Retry, a Synchronisation choice or the
no-placement ability opportunity. The offered die's value is visible to the other player. If the partner
has no die in hand there is no exchange, so the action is not offered. Reserve dice are not in
hand; an unused Engine Out die still is. Each pilot sees the value received, but it is not
announced publicly. In hot-seat play, switch pilots to use an out-of-turn ability.

---

## 8. Modules

Each module is described as: **Setup**, **Rules**, **Engine** (where it plugs into the round).

### 8.1 Fuel
- **Setup:** fuel gauge = 20. Add the Fuel slot (Either, any value).
- **Rules:** placing a die on Fuel reduces fuel by the die's value. At the end of the round, if no
  die was placed on Fuel, reduce fuel by 6 **(tunable)**, including in the final round. Zero is
  safe; moving below 0 reaches X and immediately loses the game. There is no refuelling action.
- **Engine:** new slot; end-of-round step; immediate loss check.

### 8.2 Fuel Leak
- **Setup:** as Fuel, but the Fuel slot is blocked.
- **Rules:** when Thrust resolves, reduce fuel by `|cpt − fo| + 1`. No end-of-round penalty.
- **Compatibility:** Fuel and Fuel Leak are alternatives and cannot both be active.
- **Engine:** blocks a slot; post-Thrust step.

### 8.3 Trainee
- **Setup:** shuffle the 6 trainee tokens (values 1–6) face up into a row on the Trainee board.
- **Rules:** on your turn, place any die on your Training slot, as long as its value differs from
  the value of the token nearest your end of the row. Take that token and immediately place it as
  a die-substitute on any slot you could legally use (your seat restrictions apply, token value is
  the value). Resolve normally. Trainee tokens cannot be modified by Focus and cannot go on Focus
  slots. Each Training slot holds one die per round.
- **Win condition (W5):** the row must be empty at the end of the final round.
- Scenario validation requires enough remaining rounds to use all six tokens and enough dice
  for mandatory controls, landing equipment and initial traffic.
- **Engine:** new slots; a compound action (place die + place token); win condition.

### 8.4 Wind
- **Setup:** the plane points at +3 on the white central space. The 20 positions clockwise are
  `[+3, +3, +2, +2, +1, 0, −1, −2, −2, −3, −3, −3, −2, −2, −1, 0, +1, +2, +2, +3]`
  **(tunable)**.
- **Rules:** right after Attitude resolves (even if tilt didn't change), rotate the dial by `tilt`
  positions (toward CPT = counterclockwise, toward FO = clockwise; wraps). When Thrust resolves, add the
  dial's current value to Speed — this also applies in the final round.
- **Reversed (`wind_reverse: true`):** turn the ring 180 degrees; at a given plane orientation
  its values are negated, so the initial modifier is −3. The setting defaults to `false` and
  requires the Wind module.
- **Engine:** post-Attitude step; Speed modifier.

### 8.5 Icy Runway
- **Setup:** replace the Brakes station with the Icy Brake ladder: 4 rungs with values 2, 3, 4, 5.
  Each rung has one CPT-only slot and one slot open to either pilot.
- **Rules:** a rung is completed when, in the same round, both its slots hold dice showing the
  rung's value. Completing a rung sets `brake_rating` to the rung value (and 6 after the last rung
  **(tunable)**). Rungs must be completed in order. You may not play on rungs that are already
  completed. Several rungs may be completed in one round. A die on a half-filled rung at end of
  round is wasted.
- **Win condition (W5):** all 4 rungs completed.
- Scenario validation checks that the remaining rounds and usable dice can cover the ladder,
  mandatory controls, landing equipment and initial traffic, accounting for Stuck Gear,
  Engine Out and custom dice and rung counts.
- The final speed must be strictly below the marker; the marker past 5 permits speed at most 5.
- **Engine:** replaces a station; pair-completion check; end-of-round cleanup; win condition.

### 8.6 Stuck Gear (scenario rule)
- Block all Gear slots. W2 only requires Flaps. `low` stays at its start value. With System
  Faults, use only tokens clearable by the Captain: F1, F4 and F6.

### 8.7 Engine Out (scenario rule)
- Block both Thrust slots. Thrust is no longer mandatory. Each player rolls normally and may
  use any 3 of their 4 dice, leaving the last unused. At end of round, the plane advances 1 segment (with the
  normal per-step checks) and descends as usual, except in the final round. The final-round
  Speed is treated as 0.
- Low Visibility uses the normal hand and reserve: replacement dice are drawn as usual.
- With a custom dice count, each player can use all but one die; at least two dice are required.
- Engine Out cannot be combined with Fuel, Fuel Leak or Wind.
- The approach track must have the same number of spaces as the remaining altitude track.
  Scenario validation checks this, including any spaces skipped by Late Clearance.

### 8.8 Timer
- **Rules:** start the timer (60 s) immediately after rolling. It runs during setup choices,
  Rerolls and ability windows; placement ends when it runs out. Unplaced dice are ignored, then the Mandatory check applies
  as usual.
- **Engine:** a deadline in game time (the engine passes the time in, so tests stay
  deterministic and the timer stops while the game is paused).

### 8.9 System Faults
- **Setup:** 6 fault tokens shuffled face down, except with Stuck Gear (§8.6). Each targets a
  station and requires a die to clear:

  | Token | Disables | Cleared by |
  |---|---|---|
  | F1 | Focus | Either pilot, value 1 |
  | F2 | Brakes (or the Icy ladder) | FO die, value 2 |
  | F3 | Gear | FO die, value 3 |
  | F4 | Flaps | CPT die, value 4 |
  | F5 | CPT Comms | FO die, value 5 |
  | F6 | FO Comms | CPT die, value 6 |

- **Rules:** for each `Fault` event on the current space (§5.1), reveal one random hidden token,
  while any remain. While active,
  the targeted spaces cannot be used. A player may place a die matching the token's
  seat and value onto the token: the token is removed, and the die is out of play for the rest of
  the round with no other effect. Active faults do not prevent winning.
- **Engine:** route event; placement restriction; new temporary slot.

### 8.10 Weather (altitude effects)
Applies during the round in which the current altitude step has the symbol.
- **Turbulence:** each time a player places a die, they reroll all their remaining unplaced dice.
- **Low Visibility:** each player rolls only 2 dice; the other 2 form a reserve. The first two times
  a player places a die, they take one reserve die, roll it and add it to their hand
  (they never hold more than 2).
- **Both:** as Low Visibility, but when taking a reserve die, roll both dice in hand.
- **Engine:** roll-phase modifier; post-placement step.

### 8.11 Late Clearance
- Start the number of spaces specified by the scenario below the profile's first space. Skip all
  earlier spaces and their effects; their Retry tokens remain in the general supply. Apply the starting space's own
  Retry, first-player and weather effects normally. Each skipped space removes one round.
- Scenario data uses `LateClearance`. Set `late_clearance_offset: 2` (for example) to skip
  two spaces; the default is 1. The offset
  must be positive and leave at least two spaces: one regular round and the final landing round.
  A non-default offset requires the module. Engine Out's route-length check uses the remaining
  rounds.

### 8.12 Radio Silence
- **Setup:** the route must have at least one `RadioSilence` event.
- **Rules:** if the event is present on the current segment at end of round, the next round has no Briefing.
  The crew goes straight from the end of the round to the roll.

---

## 9. Scenario Data

### 9.1 Difficulty tiers
`Routine` → `Challenging` → `Expert` → `Legendary`. The tier is a label; difficulty comes from the
data.

### 9.2 Descent profiles (original)

Listed from step 0 (top) to ground. `C` = Captain first, `F` = FO first, `R` = Retry,
`T` = Turbulence, `V` = Low Visibility.

| Profile | 6000 | 5000 | 4000 | 3000 | 2000 | 1000 | 0 (ground) |
|---|---|---|---|---|---|---|---|
| **Calm** | C R | F | C | F R | C | F | C |
| **Brisk** | C R | F | C | F | C | F | C |
| **Squall** | C R | F T | C T | F V | C V | F V | C |
| **Fogbank** | C R | F | C V | F V | C V R | F V | C |
| **Tempest** | C R | F T | C T | F T V | C T V | F | C V |
| **Turbulent** | C R | F T | C T | F T | C T R | F | C |

### 9.3 Routes (original sample set)

Segments are listed **from start (index 0) to runway**. Notation per segment:
`traffic` / `+Nd` traffic dice / `H[...]` heading window (allowed tilts) / `!F` fault / `!S` radio silence.
Unlisted fields are zero/none.

**R00 — Yulmere Field (7 segments)**
`0` · `0` · `1` · `2` · `1` · `3` · `2 (runway)`

**R01 — Ravenkirk Field (7 segments)**
`0` · `0` · `1` · `0` · `1` · `0` · `2 (runway)`

**R02 — Marbella Coast (8 segments)**
`+1d` · `1` · `0` · `2` · `1 +1d` · `0` · `2` · `1 (runway)`

**R03 — Highvale Pass (7 segments)**
`0` · `1 H[-2..0]` · `0` · `0 H[-1..1]` · `2` · `1 H[0..2]` · `1 (runway)`

**R04 — Port Nantes (8 segments)**
`+2d` · `1` · `1 +1d` · `0` · `2 !F` · `1` · `0 +1d` · `1 (runway)`

**R05 — Tarnvale Field (7 segments)**
`0` · `1` · `0` · `1` · `0` · `1` · `1 (runway)`

**R06 — Kestrel Sound (6 segments)**
`+2d` · `1 H[-1..0]` · `1` · `1 H[0..1]` · `0 !S` · `2 (runway)`

**R07 — Odenmark Ridge (9 segments)**
`0` · `1 H[-2..-1]` · `0 !F` · `1 +1d` · `0 H[-1..1]` · `2` · `0 H[1..2]` · `1` · `1 (runway)`

**R08 — Saltmere International (7 segments)**
`+1d` · `1` · `0 H[-1..1]` · `0` · `1 H[0]` · `1` · `2 (runway)`

**R09 — Glacier Strip (7 segments)**
`+2d` · `0 H[-1..0]` · `1` · `0 H[0..1] !S` · `1 +1d` · `0 H[0]` · `1 (runway)`

### 9.4 Scenarios (original sample set)

The original 15 scenarios below coexist with 55 scenarios transcribed from the approach artwork.
Artwork-derived routes and scenarios share airport-based IDs, with a suffix where an airport
has multiple tracks (for example `KBP-1`). NZIR's penguin marker is recorded on the route
and displayed on the track.
Difficulty is assigned to each scenario, so scenarios sharing a route may have different tiers.

| ID | Name | Tier | Route | Profile | Modules / rules | Abilities | Extra setup |
|---|---|---|---|---|---|---|---|
| S00 | First Flight | Routine | R00 | Calm | — | 0 | Tutorial: traffic only. |
| S01 | Rough Air | Routine | R01 | Turbulent | — | 0 | |
| S02 | Coastal Approach | Routine | R02 | Calm | — | 1 | |
| S03 | Fuel Watch | Routine | R01 | Calm | Fuel | 2 | |
| S04 | Training Flight | Routine | R02 | Calm | Trainee | 1 | |
| S05 | Mountain Gusts | Challenging | R03 | Brisk | Wind, Late Clearance | 1 | |
| S06 | Warning Lights | Challenging | R04 | Brisk | System Faults | 2 | |
| S07 | Running on Fumes | Challenging | R03 | Calm | Fuel | 2 | |
| S08 | Black Ice | Challenging | R05 | Calm | Icy Runway | 2 | |
| S09 | Leaking Tank | Expert | R06 | Squall | Fuel Leak, Timer, Radio Silence | 1 | |
| S10 | Ridge Instructor | Expert | R07 | Fogbank | Trainee, Wind, System Faults | 0 | |
| S11 | Dead Stick | Challenging | R03 | Calm | Engine Out, Icy Runway | 2 | |
| S12 | Jammed Wheels | Expert | R07 | Turbulent | Stuck Gear, System Faults (F1, F4, F6 only) | 1 | +1 traffic on segment 3. |
| S13 | Holding Over Saltmere | Legendary | R08 | Tempest | Fuel, Timer | 2 | |
| S14 | Glacier Checkride | Legendary | R09 | Calm | Wind (reversed), Icy Runway, Trainee, Radio Silence | 2 | |

Every module, route and profile is used by at least one scenario, as is extra traffic (data tests
check this). Abilities are dealt
at random, so every ability turns up over time in the scenarios that have them.

---

## 10. Notes for the Rules Engine

### 10.1 State (minimum)
Seat hands (dice values, hidden per seat), slot occupants, persistent lights, `tilt`, `low`, `high`,
`brake_rating`, route (segments with live traffic counts), `current`, descent `step`, Focus/Retry
counts, traffic supply, module state (fuel, trainee row, dial, faults, ladder), ability usage
counters, turn holder, round phase, game result.

### 10.2 Actions and phases
The player actions, phases, events and module state are defined in
[architecture.md](architecture.md) §4. Each action is validated by the engine; an invalid action
returns an error and changes nothing.

### 10.3 Randomness and hidden information
- All randomness goes through an injected seeded RNG (reproducible tests, replay, network sync).
- The engine knows all dice; each player's **view** hides the partner's unplaced dice except a
  die offered through Working Together.
  Network/AI players receive views, never the full state.

### 10.4 Rule clarifications
1. Heading windows check the segment being **left** (and any segment passed through).
2. Comms beyond the runway has no effect.
3. A player with no die that fits any slot (or no dice left) skips their turn; the partner
   continues. If neither can place, eligible pilots may use an ability or decline before the
   leftover dice are ignored and the round ends.
4. Retry is spent by the active player before placing; both players then reroll once.
5. Trainee tokens can fill mandatory slots.
6. Traffic die faces are 2, 3, 3, 4, 4 and 5, with equal probability.
7. The Briefing is an explicit step: both players confirm they are ready (in any order) before
   the round starts and the dice are rolled.
8. A player leaving the game for good loses it for the crew, unless the host lets the computer
   take the seat.
9. Engine Out: the plane does not auto-advance at the end of the final round.
10. Synchronisation's Traffic die is extra and does not change whose turn follows.
11. Working Together restores the interrupted phase after the exchange.
12. Ability use does not consume a die placement.
13. Fault F2 also disables the Icy Brake ladder.
14. The Fuel penalty also applies at the end of the final round.
15. The Timer starts after rolling and covers placement, Rerolls and ability windows. It does
    not run during the Briefing.
16. A fault-disabled space cannot accept dice or Trainee tokens until the fault is cleared.
17. When a revealed fault has no tokens left to draw, nothing is revealed.
18. Under Low Visibility with Engine Out, players draw replacements normally and leave one die
    unused after their allowed placements.
