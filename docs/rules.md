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
| **Module** | Optional rule package activated by a scenario (fuel, trainee, crosswind, …). |
| **Scenario** | A full game setup: route + descent profile + modules + abilities count + extra setup. |

---

## 2. Components (conceptual)

Everything the engine must model, where each thing may be placed, and how many there are.

### 2.1 Core components

| Component | Qty | Possible locations | Notes |
|---|---|---|---|
| CPT die (blue d6) | 4 | CPT hand (hidden) → any slot allowed to CPT → returned at end of round | |
| FO die (orange d6) | 4 | FO hand (hidden) → any slot allowed to FO → returned at end of round | |
| Traffic die (neutral d6) | 1 | rolled only, never stays on the panel (except via abilities) | Standard 1–6 faces. **(tunable)** |
| Traffic token | 12 | supply ↔ route segments | Limited supply. If supply is empty, no more traffic is added. |
| Focus token | 3 | supply ↔ Focus Bank (max 3 on the panel) | Shared by both players. |
| Retry token | 2 | descent-profile steps → Retry Bank → supply (spent) | |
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
| Fuel gauge (integer) | Fuel / Fuel Leak | 1 | Starts at 20 **(tunable)**; loss at ≤ 0. |
| Fuel slot | Fuel | 1 | Panel; either seat, any value. |
| Trainee board | Trainee | 1 | Row of 6 token positions, plus 1 CPT training slot and 1 FO training slot at the ends. |
| Trainee tokens (values 1–6) | Trainee | 6 | Trainee board → taken by a player → placed on a slot as a die-substitute → discarded at end of round. |
| Blocker marker | various | ≥ 6 | Placed on a slot to make it unusable (e.g. disabled Fuel slot, stuck gear, dead engines). |
| Crosswind dial (integer position) | Crosswind | 1 | Ring of 8 positions; starts at 0. |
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

**Thrust.** Resolve when the second die is placed. `speed = cpt + fo + modifiers` (e.g. crosswind).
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

### 3.3 Focus tokens (die modification)

When placing a die, the player may spend any number of Focus tokens; each changes the die's value
by +1 or −1. The result must stay within 1–6 (no wrap-around). Tokens are shared by both players
and persist across rounds. The *modified* value is what is checked against the slot and resolved.

### 3.4 Retry tokens

At the start of a round, if the current altitude step shows a Retry icon, move one Retry token from
the supply to the Retry Bank. During the Placement phase, the player whose turn it is may spend one
Retry token (before placing). Then **each** player may reroll any subset of their unplaced dice,
once. Engine note: this is a two-player sub-step — both players must submit their reroll choice
before play continues.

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
   - **Fault:** reveal one hidden Fault token (if any remain).
4. **Roll:** each player rolls their dice secretly (some modules change how many dice are rolled).

### 5.2 Phase 2 — Placement

- Players alternate turns, starting with the current step's `first_player`.
- On a turn, the active player places exactly **one** die (or trainee token) on a legal slot, and
  its effect resolves immediately. Before placing, they may spend Retry and/or Focus tokens.
- If the active player has no dice left but the partner does, the partner keeps taking turns.
- The phase ends when all dice are placed (or the Timer runs out — §8.8).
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
2. **Module end-of-round steps** (e.g. Fuel penalty, unresolved Icy Brake dice returned).
3. **RadioSilence:** if the current segment has `RadioSilence`, flag the next round to skip the Briefing.
4. **Descend:** `step += 1`.
5. Return all dice; discard placed trainee tokens; clear all slot occupants (persistent lights stay).
6. **Arrival check:**
   - runway reached **and** ground step reached → next round is the **Final Round**.
   - ground step reached but runway **not** reached → **loss (Short Landing)**.
   - runway reached early → keep playing (holding pattern; any further advance is an Overshoot).
   - otherwise → next round.

### 5.4 Final Round

Played normally, except Thrust does not advance the plane; it records `final_speed`.
At the end of the round (after the Mandatory check), the crew **wins** if all of the following hold:

| # | Condition |
|---|---|
| W1 | No traffic tokens remain anywhere on the route. |
| W2 | All Gear legs and all Flap stages are deployed (unless the scenario exempts them). |
| W3 | `tilt == 0`. |
| W4 | `final_speed ≤ brake_rating`. |
| W5 | Every active module's win condition holds (e.g. all trainee tokens taken, icy ladder complete, fuel > 0). |

Otherwise → **loss (Rough Landing)**, with the failed conditions reported.

### 5.5 Loss conditions (summary)

| Code | When | Trigger |
|---|---|---|
| `Stall` | immediately | `|tilt| > max_tilt` after Attitude resolves. |
| `Collision` | immediately | Leaving a segment that holds traffic. |
| `Overshoot` | immediately | Leaving the runway segment. |
| `OffCourse` | immediately | Leaving a segment with a heading window while tilt is outside it. |
| `OutOfFuel` | immediately | Fuel ≤ 0 (Fuel / Fuel Leak modules). |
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

## 7. Special Abilities (original set)

Each scenario lists how many abilities are in play (0–2). Abilities are shared by the crew unless
stated otherwise. Abilities are used on your turn and don't use up the turn; each has its own
usage counter.

| # | Name | Timing / limit | Effect |
|---|---|---|---|
| A1 | **Steady Hands** | Once per round | When Attitude resolves, reduce the tilt change by 1 (minimum 0). Used before the pair resolves; spent when used. |
| A2 | **Second Look** | Once per game per player | Reroll one of your own unplaced dice. |
| A3 | **Mirror Image** | Once per game (crew) | Before placing, turn one of your dice to its opposite face (value becomes 7 − value). |
| A4 | **Tower Liaison** | Passive | A Comms die may target either `value − 1` or `value` segments ahead (chosen when placing). |
| A5 | **Spare Thermos** | Passive | Focus Bank capacity becomes 4; start the game with 1 Focus token. |
| A6 | **Feathered Throttle** | Once per round | If the two Thrust dice differ by exactly 1, you may advance one segment less than normal. Used before the pair resolves; spent when used. |
| A7 | **Cross-Check** | Once per round | After a player places on Gear or Flaps, the partner may immediately place a die on Comms out of turn. Declining doesn't use it up. |
| A8 | **Calm Voice** | Once per game | Cancel the effect of a just-revealed Fault token (it is removed without effect). |

---

## 8. Modules

Each module is described as: **Setup**, **Rules**, **Engine** (where it plugs into the round).

### 8.1 Fuel
- **Setup:** fuel gauge = 20. Add the Fuel slot (Either, any value).
- **Rules:** placing a die on Fuel reduces fuel by the die's value. At end of round, if no die was
  placed on Fuel this round, reduce fuel by 6 **(tunable)**, also in the final round. Fuel ≤ 0 at
  any time → `OutOfFuel`.
- **Engine:** new slot; end-of-round step; immediate loss check.

### 8.2 Fuel Leak
- **Setup:** as Fuel, but the Fuel slot is blocked.
- **Rules:** when Thrust resolves, reduce fuel by `|cpt − fo| + 1`. No end-of-round penalty.
- **Engine:** blocks a slot; post-Thrust step.

### 8.3 Trainee
- **Setup:** shuffle the 6 trainee tokens (values 1–6) face up into a row on the Trainee board.
- **Rules:** on your turn, place any die on your Training slot, as long as its value differs from
  the value of the token nearest your end of the row. Take that token and immediately place it as
  a die-substitute on any slot you could legally use (your seat restrictions apply, token value is
  the value). Resolve normally. Trainee tokens cannot be modified by Focus and cannot go on Focus
  slots. Each Training slot holds one die per round.
- **Win condition (W5):** the row must be empty at the end of the final round.
- **Engine:** new slots; a compound action (place die + place token); win condition.

### 8.4 Crosswind
- **Setup:** dial at position 0 on an 8-position ring. Values by position:
  `[+2, +1, 0, −1, −2, −1, 0, +1]` **(tunable)**.
- **Rules:** right after Attitude resolves (even if tilt didn't change), rotate the dial by `tilt`
  positions (negative = one direction, positive = the other; wraps). When Thrust resolves, add the
  dial's current value to Speed — this also applies in the final round.
- **Variant — Headwind:** same, but values are negated.
- **Engine:** post-Attitude step; Speed modifier.

### 8.5 Icy Runway
- **Setup:** replace the Brakes station with the Icy Brake ladder: 4 rungs with values 2, 3, 4, 5.
  Each rung has one CPT slot and one FO slot.
- **Rules:** a rung is completed when, in the same round, both its slots hold dice showing the
  rung's value. Completing a rung sets `brake_rating` to the rung value (and 6 after the last rung
  **(tunable)**). Rungs must be completed in order. You may not play on rungs that are already
  completed. Several rungs may be completed in one round. A die on a half-filled rung at end of
  round is wasted.
- **Win condition (W5):** all 4 rungs completed.
- **Engine:** replaces a station; pair-completion check; end-of-round cleanup; win condition.

### 8.6 Stuck Gear (scenario rule)
- Block all Gear slots. W2 only requires Flaps. `low` stays at its start value.

### 8.7 Engine Out (scenario rule)
- Block both Thrust slots. Thrust is no longer mandatory. After rolling, each player sets aside 1
  die (only 3 are used). At end of round, the plane automatically advances 1 segment (with the
  normal per-step checks) and descends as usual, except in the final round. The final-round
  Speed is treated as 0.
- With Low Visibility, the set-aside step is skipped and each player has one reserve die fewer.
- The plane moves exactly one segment per round, so the route must have one segment per round
  before the final one (the data loader checks this).

### 8.8 Timer
- **Rules:** placement ends when a timer (60 s) runs out. The timer keeps running during a
  Reroll and a Cross-Check window. Unplaced dice are ignored, then the Mandatory check applies
  as usual.
- **Engine:** a deadline in game time (the engine passes the time in, so tests stay
  deterministic and the timer stops while the game is paused).

### 8.9 System Faults
- **Setup:** 6 fault tokens shuffled face down. Each targets a station and requires a die to clear:

  | Token | Disables | Cleared by |
  |---|---|---|
  | F1 | Focus | FO die, value 2 |
  | F2 | Brakes (or the Icy ladder) | CPT die, value 5 |
  | F3 | Gear | FO die, value 4 |
  | F4 | Flaps | CPT die, value 3 |
  | F5 | CPT Comms | FO die, value 6 |
  | F6 | FO Comms | CPT die, value 1 |

- **Rules:** when a `Fault` event triggers (§5.1), reveal one random hidden token. While active,
  dice placed on the targeted station have no effect. A player may place a die matching the token's
  seat and value onto the token: the token is removed, and the die is out of play for the rest of
  the round with no other effect. Active faults do not prevent winning.
- **Engine:** route event; slot-effect suppression; new temporary slot.

### 8.10 Weather (altitude effects)
Applies during the round in which the current altitude step has the symbol.
- **Turbulence:** each time a player places a die, they reroll all their remaining unplaced dice.
- **Low Visibility:** each player rolls only 2 dice; the other 2 form a reserve. The first two times
  a player places a die, they take one reserve die, roll it and add it to their hand
  (they never hold more than 2).
- **Both:** as Low Visibility, but when taking a reserve die, roll both dice in hand.
- **Engine:** roll-phase modifier; post-placement step.

### 8.11 Late Clearance
- Start at descent step 1 instead of 0 (skipping its Retry token and one round).

### 8.12 Radio Silence
- Route event: if present on the current segment at end of round, the next round has no Briefing.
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

**YUL — Yulmere Field (Routine, 7 segments)**
`0` · `0` · `1` · `2` · `1` · `3` · `2 (runway)`

**RVK — Ravenkirk Field (Routine, 7 segments)**
`0` · `0` · `1` · `0` · `1` · `0` · `2 (runway)`

**MRB — Marbella Coast (Routine, 8 segments)**
`+1d` · `1` · `0` · `2` · `1 +1d` · `0` · `2` · `1 (runway)`

**HLV — Highvale Pass (Challenging, 7 segments)**
`0` · `1 H[-2..0]` · `0` · `0 H[-1..1]` · `2` · `1 H[0..2]` · `1 (runway)`

**PNT — Port Nantes (Challenging, 8 segments)**
`+2d` · `1` · `1 +1d` · `0` · `2 !F` · `1` · `0 +1d` · `1 (runway)`

**TVL — Tarnvale Field (Challenging, 7 segments)**
`0` · `1` · `0` · `1` · `0` · `1` · `1 (runway)`

**KRS — Kestrel Sound (Expert, 6 segments)**
`+2d` · `1 H[-1..0]` · `1` · `1 H[0..1]` · `0 !S` · `2 (runway)`

**ODN — Odenmark Ridge (Expert, 9 segments)**
`0` · `1 H[-2..-1]` · `0 !F` · `1 +1d` · `0 H[-1..1]` · `2` · `0 H[1..2]` · `1` · `1 (runway)`

**SLT — Saltmere International (Legendary, 7 segments)**
`+1d` · `1` · `0 H[-1..1]` · `0` · `1 H[0]` · `1` · `2 (runway)`

**GLC — Glacier Strip (Legendary, 7 segments)**
`+2d` · `0 H[-1..0]` · `1` · `0 H[0..1] !S` · `1 +1d` · `0 H[0]` · `1 (runway)`

### 9.4 Scenarios (original sample set)

| ID | Name | Route | Profile | Modules / rules | Abilities | Extra setup |
|---|---|---|---|---|---|---|
| S00 | First Flight | YUL | Calm | — | 0 | Tutorial: traffic only. |
| S01 | Rough Air | RVK | Turbulent | — | 0 | |
| S02 | Coastal Approach | MRB | Calm | — | 1 | |
| S03 | Fuel Watch | RVK | Calm | Fuel | 2 | |
| S04 | Training Flight | MRB | Calm | Trainee | 1 | |
| S05 | Mountain Gusts | HLV | Brisk | Crosswind, Late Clearance | 1 | |
| S06 | Warning Lights | PNT | Brisk | System Faults | 2 | |
| S07 | Running on Fumes | HLV | Calm | Fuel | 2 | |
| S08 | Black Ice | TVL | Calm | Icy Runway | 2 | |
| S09 | Leaking Tank | KRS | Squall | Fuel Leak, Timer | 1 | |
| S10 | Ridge Instructor | ODN | Fogbank | Trainee, Crosswind | 0 | |
| S11 | Dead Stick | HLV | Calm | Engine Out, Icy Runway | 2 | |
| S12 | Jammed Wheels | ODN | Turbulent | Stuck Gear, System Faults (F1, F4, F6 only) | 1 | +1 traffic on segment 3. |
| S13 | Holding Over Saltmere | SLT | Tempest | Fuel, Timer | 2 | |
| S14 | Glacier Checkride | GLC | Calm | Headwind, Icy Runway, Trainee | 2 | |

Every module, route and profile is used by at least one scenario, and so are extra traffic and
a fault selection (data tests check this). Abilities are dealt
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
- The engine knows all dice; each player's **view** hides the partner's unplaced dice.
  Network/AI players receive views, never the full state.

### 10.4 Rule clarifications
1. Heading windows check the segment being **left** (and any segment passed through).
2. Comms beyond the runway has no effect.
3. A player with no die that fits any slot (or no dice left) skips their turn; the partner
   continues. If neither can place, the leftover dice are ignored and the round ends.
4. Retry is spent by the active player before placing; both players then reroll once.
5. Trainee tokens can fill mandatory slots.
6. Traffic dice use a standard d6.
7. The Briefing is an explicit step: both players confirm they are ready (in any order) before
   the round starts and the dice are rolled.
8. A player leaving the game for good loses it for the crew, unless the host lets the computer
   take the seat.
9. Engine Out: the plane does not auto-advance at the end of the final round.
10. Cross-Check: the partner's Comms placement is extra; whose turn it is does not change.
11. Calm Voice: when a fault is revealed, either player may use it (the first one to do so).
12. Abilities are used on the player's own turn and don't use up the turn. Steady Hands and
    Feathered Throttle apply to the next resolution of their pair.
13. Fault F2 also disables the Icy Brake ladder.
14. The Fuel penalty also applies at the end of the final round.
15. The Timer covers the whole placement phase, including a Reroll and a Cross-Check window.
    It does not run during the Briefing, Engine Out's set-aside step or a Calm Voice window.
16. A die placed on a station a fault disables never counts, even after the fault is cleared
    that round: an Icy rung with one such die is not completed when the partner adds theirs.
17. When a revealed fault has no tokens left to draw, nothing is revealed and no Calm Voice
    window opens.
18. Under Low Visibility with Engine Out, the die that would be set aside is the reserve's last,
    so there is no set-aside step.
