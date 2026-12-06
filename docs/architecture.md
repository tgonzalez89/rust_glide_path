# Architecture

The code architecture of **Glide Path** (see [rules.md](rules.md)) and of the **tabletop
engine** it is built on.

- [rust_tabletop](https://github.com/tgonzalez89/rust_tabletop): the game-agnostic `tabletop-*`
  crates, with Tic-Tac-Toe and Counterplay as example games and as the engine's test bed.
- [rust_glide_path](https://github.com/tgonzalez89/rust_glide_path): Glide Path only. It
  depends on the engine through git, and during development a `[patch]` in its
  `.cargo/config.toml` points at the `../rust_tabletop` checkout, so engine changes show up at
  once.

Sections 2–3 describe the engine; sections 4–8 describe Glide Path.

---

## 1. Goals

1. **The rules are the single authority.** Nothing changes game state except an action the
   rules validate.
2. **Generic engine.** Sessions, players (human, AI, remote), networking, saves and menus know
   nothing about dice or planes. A game implements one trait, plus its own AI and front end.
3. **Players are interchangeable.** Each seat can be human, AI or remote, in any combination,
   without the rules or the front end changing. One front end may play both seats (hot-seat).
4. **Hidden information is first-class.** Each seat only receives *its own view* and the events
   it may see. AIs and remote clients cannot cheat, even by accident. The machine that runs the
   session (the host, or the only computer in a local game) holds the full state, so this is a
   guarantee for remote players and AIs, not against the host.
5. **Deterministic.** All randomness comes from a seeded RNG owned by the engine, and all time
   from game time passed in with each input. A game replays exactly from its config, seed and
   recorded inputs.
6. **Data-driven rules.** Routes, descent profiles and scenarios are data files; modules and
   abilities are switched on by the scenario, and their state is public data the views show.

---

## 2. Layers

```mermaid
flowchart TB
  subgraph gp[rust_glide_path]
    app[glide-path-app<br/>menus, setup, saves,<br/>terminal and Bevy front ends]
    ai[glide-path-ai<br/>strategies]
    rules[glide-path-rules<br/>impl Game, data]
  end
  subgraph tt[rust_tabletop]
    table[tabletop-table<br/>view model, setup]
    menu[tabletop-menu<br/>menu model]
    net[tabletop-net<br/>host, client]
    save[tabletop-save<br/>save files, autosave]
    session[tabletop-session<br/>runtime, seats, AI driver]
    core[tabletop-core<br/>Game, Engine, Replay, clocks]
    testkit[tabletop-testkit<br/>conformance checks]
  end
  app --> table & menu & ai & rules
  ai --> rules & session
  rules --> core
  table --> net & save & session
  net --> session
  save --> session
  session --> core
  testkit -.dev.-> core & session & net
```

Arrows only point down. `tabletop-core` has no I/O and no threads. The rules crate depends only
on `tabletop-core` (plus `serde`, `ron` and `thiserror`); gameplay is independent of files,
while the external catalogue loader reads RON data from disk.

`rust_glide_path` layout:

```text
Cargo.toml                  # [workspace]: members, package metadata, lints, dependencies
.cargo/config.toml          # cargo lint / cargo test-all, and the [patch] to ../rust_tabletop
data/                       # versioned official RON catalogue; optional ignored custom overrides
crates/
  glide-path-rules/         # state, panel, route, descent, phases, modules, abilities, data loading
    src/game/               # GlidePath and impl Game; phases and actions; round; turn; abilities
    src/data/               # definitions (RON), Catalogue and Scenario, validation
    src/state.rs            # Core: the state the rules touch, and the station effects
    src/placing.rs          # Placing: the one placement legality check
    src/formulas.rs         # the rules' arithmetic, shared with the AI
    src/view.rs             # CockpitView and its questions for front ends
    src/testing.rs          # shared test helpers (games in Placement, acting as a seat)
    tests/                  # conformance and golden games
  glide-path-ai/            # Random and Steady pilots, weights, the AI catalogue, play/in_parallel
    examples/               # survey and tune (AI evaluation tools)
  glide-path-app/           # the glide-path binary: menus, setup, saves, flight; ui/cli and ui/bevy_ui
```

---

## 3. The engine (`rust_tabletop`)

### 3.1 `tabletop-core`: rules contract and engine

A game is a **state type** that implements `Game`. Its associated types are serializable, which
makes it a `NetGame` automatically (needed for saves and network play).

```rust
pub type GameRng = rand_chacha::ChaCha8Rng;
pub type Events<G> = Vec<Visible<<G as Game>::Seat, <G as Game>::Event>>;

/// What a game may use while changing state.
pub struct Ctx<'a> { pub rng: &'a mut GameRng, pub now: Duration }

pub trait Game: Clone + Debug + Send + 'static {
    type Seat: Copy + Eq + Hash + Debug + Send + 'static;
    type Config: Clone + Debug + Send + 'static;
    type Action: Clone + Debug + Send + 'static;
    type Event: Clone + Debug + Send + 'static;
    type View: Clone + PartialEq + Debug + Send + 'static;   // unchanged views are not resent
    type Outcome: Clone + Debug + Send + 'static;
    type Error: std::error::Error + Clone + Send + 'static;

    fn seats(config: &Self::Config) -> Result<Vec<Self::Seat>, Self::Error>;
    fn new(config: &Self::Config, ctx: &mut Ctx<'_>) -> Result<Setup<Self>, Self::Error>;
    fn status(&self) -> Status<Self::Seat, Self::Outcome>;
    fn apply(&mut self, seat: Self::Seat, action: Self::Action, ctx: &mut Ctx<'_>)
        -> Result<Events<Self>, Self::Error>;
    fn view(&self, seat: Self::Seat) -> Self::View;
    fn deadline(&self) -> Option<Duration> { None }                       // game time
    fn on_timeout(&mut self, _ctx: &mut Ctx<'_>) -> Events<Self> { Vec::new() }
    fn on_leave(&mut self, seat: Self::Seat, ctx: &mut Ctx<'_>) -> Events<Self>;
    fn reversal(&self, _seat: Self::Seat, _action: &Self::Action) -> Reversal { Reversal::Never }
}

pub enum Status<S, O> { Awaiting(Vec<S>), Finished(O) }
pub struct Visible<S, E> { pub audience: Audience<S>, pub event: E }
pub enum Audience<S> { All, Only(S), AllExcept(S), Seats(Vec<S>), AllExceptSeats(Vec<S>) }
pub enum Reversal { Never, WithConsent, Free }
```

- **`Status::Awaiting(Vec<Seat>)`** covers normal turns (one seat) and simultaneous decisions
  (several seats, each acting once), such as Glide Path's Briefing and Reroll.
- **Game time.** `ctx.now` is the time since the game started; it stands still while the game
  is paused. A game reports its next `deadline()`, and the runtime calls `on_timeout` when it
  is reached. Timeouts are recorded in the replay, so replays stay exact. `clock` provides a
  `Timer`, a `ChessClock`, a `ResponseWindow` (simultaneous answers decided by priority, not
  by network speed) and `earliest()` to combine deadlines.
- **`on_leave`** decides what happens when a seat leaves for good (forfeit, drop out, ...).
- **`reversal`** says whether an action may be taken back: never (it revealed something, such
  as a die roll), with the others' consent, or freely.
- **Choosing actions.** A view can implement `LegalActions` (a flat list) or
  `choice::ActionTree`: the options one decision at a time ("which die" → "which slot" → "how
  much Focus"). Front ends walk the tree with `ChoicePath` and can go back a step. The engine
  still receives one complete action, so compound actions need no extra phases.

`Engine<G>` owns the state, the RNG and the record:

- `submit(seat, action, now)` rejects the action if the game is over, the seat is not awaited
  or has left. Otherwise it applies it to a clone of the state and RNG and commits only on
  success, so a rejected action changes nothing, not even the RNG.
- `advance(now)` fires deadlines that passed; `leave(seat, now)` calls `on_leave`.
- `undo_point(seats)` and `rewound(keep)` support takebacks by replaying a shorter record.
- `Replay` is `(config, seed, steps)`, where a step is an action, a timeout or a leave, each
  with its game time. `Replay::run()` rebuilds the game, checking every move again.

### 3.2 `tabletop-session`: the runtime

`spawn_session` (or `spawn_session_with(config, seed, SessionOptions)`, or `resume_session`
for a save) runs the engine on its own thread and returns one `SeatHandle` per seat. Everything
goes through `std::sync::mpsc` channels: no shared mutable state, no async runtime.

```rust
pub enum Update<G: Game> {
    State { seq: u64, epoch: u64, at: Duration, view: G::View, events: Vec<G::Event>,
            status: SeatStatus<G> },
    Rejected { error: String },
    Notice(Notice<G::Seat>),   // paused, resumed, suspended, requests and answers, undone, ...
}
pub struct SeatStatus<G: Game> {
    pub your_turn: bool, pub awaiting: Vec<G::Seat>, pub outcome: Option<G::Outcome>,
    pub deadline: Option<Duration>, pub paused: bool,
}
```

- **Whoever holds a `SeatHandle` plays that seat**: `submit`, `try_recv` (GUIs, every frame),
  `recv`/`recv_timeout` (terminal, AI), `propose(Ask)` and `answer(id, accept)` for requests,
  `leave()`.
- **Epochs.** Each state has an epoch that goes up when the game is set back or a seat changes
  hands. Actions carry the epoch they were chosen for, so a stale action is rejected rather
  than applied to a different state.
- **Requests that need consent** (`Ask::Undo`, `Pause`, `Stop`): the session asks the other
  seats and carries the request out once everyone agreed. Requests time out, and a declined
  player waits a little before asking again.
- `SessionControl` (from `Session::control()`) is the owner's side: stop, pause, undo/redo,
  reassign a seat to a new controller, watch a seat, take a snapshot.
- `SessionOptions` holds a `Recorder` (called after every change, used for autosave), whether
  takebacks are allowed, and request timings.
- **AI.** `Strategy<G>::choose(&view, &status)` sees only its seat's view. `spawn_ai(handle,
  strategy, delay)` drives a seat on a thread. A game lists its computer players as
  `AiProfile { id, name, make }` (the id is stored in saves) and has a `default_ai()`.

### 3.3 `tabletop-net`: network play

**Host-authoritative.** The host runs the only session and lends seats to remote players. The
client's `SeatHandle` is backed by a TCP connection, so front ends and AIs cannot tell local
from remote.

- **Wire format:** length-prefixed JSON frames. `ClientMsg`: `Hello`, `Rejoin{ticket}`,
  `Submit`, `Propose`, `Answer`, `Pong`, `Leave`. `ServerMsg`: `Welcome{seat, ticket,
  heartbeat}`, `Lobby{joined, needed}`, `Refused`, `Update`, `Patch`, `Ping`, `Bye`.
- **Lobby:** `host::gather` waits for N players before the session (and so any clock) starts.
- **Heartbeat and reconnection** (`NetConfig`): three missed pings mean a lost connection. The
  seat waits a grace period while the client reconnects on its own with a secret ticket; the
  handle stays the same, so front ends only see a pause.
- **Departure policy:** when a remote player leaves for good, the seat either forfeits
  (`Game::on_leave`) or a computer player takes over until someone claims it.
- **Encoding:** updates in full, or as patches against the previous one (`Encoding::Patch`).
- A modified client learns nothing extra: it only ever receives its own view. The host is
  different: its session holds every die, so a modified host could show them. Hidden
  information is guaranteed for clients, not against the host.

### 3.4 `tabletop-save`: saves

A `SaveFile` is a header (name, game id and rules version, game time to go on from, finished,
network), the seat records (who controlled each seat: local player, AI id or remote player
with ticket) and the replay. Loading replays it, checking every move again. `SaveDir` keeps a
game's named saves and two autosave slots (local and network) in the per-user data folder;
`autosaver` keeps the autosave current from the session's recorder. A joined game's reconnect
ticket is kept there too.

### 3.5 `tabletop-table` and `tabletop-menu`: front-end support

- **`Table`** holds the seats played at this computer (one or both; hot-seat is a table with
  two controlled seats) and ends the game when dropped. It takes moves back, answers the
  others' requests, pauses, saves and remembers the reconnect ticket.
- **`Model`** folds the updates into what a screen shows: latest view and status (per seat
  with `view_of` in hot-seat), whose turn, running game time and time left, messages, open
  requests and why the game ended.
- **`setup`** sets games up in the background (`Pending`, cancellable, with progress
  messages): local games, `Online::host`, `Online::resume_hosted` and `Online::join`, with
  `HostOptions` and a `LeavePolicy`. `SaveList` lists saves for the menus; `ShareInfo` shows
  the host's addresses.
- **`tabletop-menu`**: menus as data (`MenuSpec` builds each screen's items from the
  settings) plus a terminal renderer. Front ends only draw items and turn input into
  `MenuInput`s.

There is deliberately no `Ui` trait: each front end owns its loop (terminal input, GUI frames)
and drives itself from the `Table`/`Model` it holds.

### 3.6 `tabletop-testkit`: conformance checks

- `random_play` plays many random games on the engine with simulated time (timers fire,
  players leave). Every offered action must be accepted, the game must never stall, and each
  replay must rebuild every seat's view. `random_play_saved` round-trips each replay through
  JSON first.
- `network_play` plays random games with every seat on a loopback client: slow players,
  dropped connections that reconnect, both encodings. Every client must end with the host's
  view of its seat.
- Actions come from `legal` (views with `LegalActions`) or `walked` (views with
  `ActionTree`, which also checks that every action can be built one choice at a time).

---

## 4. Glide Path rules: `glide-path-rules`

### 4.1 Mapping onto `Game`

| Item | Glide Path |
|---|---|
| `Seat` | `enum Seat { Captain, FirstOfficer }` (Display: CPT / FO) |
| `Config` | `Scenario`: the resolved route, descent profile, modules, abilities (count and chosen), extra traffic and `Tuning` |
| `Action` | see §4.4 |
| `Event` | see §4.5 |
| `View` | `CockpitView`: everything public plus the seat's own hand; the partner's hand only as a count. Implements `ActionTree` (and so `LegalActions`). |
| `Outcome` | `enum Outcome { Landed, Lost(LossReason), RoughLanding(Vec<WinFailure>) }` |
| `Error` | `enum RuleError { … }` (`thiserror`), user-facing: `NotYourSlot`, `ValueNotAllowed`, `OutOfOrder`, `NotEnoughFocus`, `CannotTrain`, `NotAvailable(ability)`, … |
| `seats` | always both seats |
| `deadline` | with the Timer module: starts immediately after rolling and runs through placement, rerolls and ability windows |
| `on_timeout` | unplaced dice are dropped and the round ends (`TimeUp`) |
| `on_leave` | the crew can't fly with one pilot, so the game is lost (`LossReason::CrewLeft`). A host can instead let the computer take the seat (departure policy). |
| `reversal` | see §4.6 |

The rules crate exports `GAME_ID` and `RULES_VERSION` (used for saves) and `NETWORK_ID`
(`"glide-path/2"`, sent in the network handshake). Bump the version in both when a rules change
would make old replays play differently: old saves are then refused, and builds with different
rules can't connect.

### 4.2 State

```rust
pub struct GlidePath { core: Core, phase: Phase }

pub(crate) struct Core {
    panel: Panel,                 // slots, this round's occupants, persistent lights
    route: Route,                 // segments with live traffic, current index
    descent: Descent,             // altitude steps, current index
    hands: SeatMap<Vec<Die>>,     // unplaced dice (hidden from the partner's view)
    reserve: SeatMap<u8>,         // Low Visibility dice still to come
    tilt: i8, low: u8, high: u8, brake_rating: u8,
    focus: u8, retry: u8, retry_supply: u8, traffic_supply: u8,
    final_speed: Option<u8>, round: u16,
    modules: Modules,             // §4.3
    abilities: Abilities,         // §4.3
    placement_started: Duration,  // Timer
    tuning: Tuning,               // balance values (rules: "tunable")
}
```

**Panel = data, behaviour = station kind.**

```rust
pub struct SlotId { pub station: StationKind, pub index: u8 }   // e.g. Gear #2

pub struct Slot {
    pub id: SlotId,
    pub seat: SeatRule,           // Only(Seat) | Either
    pub values: ValueSet,         // bitmask of allowed die values
    pub after: Option<SlotId>,    // must be lit first (Flaps, Brakes, Icy rungs)
    pub once: bool,               // unusable once lit (a completed Icy rung)
    pub blocked: bool,            // blocker marker
    pub occupant: Option<Placed>, // this round's die: seat, (Focus-adjusted) value, live
    pub deployed: bool,           // persistent light
}
```

`StationKind` is a closed set: Attitude, Thrust, Comms, Gear, Flaps, Brakes, Focus, Fuel,
Training, IcyRung, Fault. The panel is built at setup from the base layout, then each module
adapts it (add the Fuel slot, replace Brakes with the Icy ladder, block Gear or Thrust, …).
Revealed faults become temporary `Fault` slots. Their targeted spaces reject placements until
the fault is cleared.

There is one legality check, `Placing` (`placing.rs`): `Panel::check` plus `Modules::check`, the
abilities in play and the crew's Focus. The engine, the view's action tree and the questions
front ends ask (§4.5) all go through it. Station effects are a `match StationKind` in
`Core::effect`; their arithmetic (`tilt_change`, `thrust_speed`, `speed_to_advance`, `feathers`,
`comms_reach`, `leak_burn`, `focus_capacity`) lives in `formulas.rs`, exported for the AI.

### 4.3 Modules and abilities

Each module's state is a field of `Modules` (a struct of options and flags, not a trait), so
the state stays `Clone + Serialize`, the views can show it, and every module is listed in one
place:

```rust
pub struct Modules {
    pub fuel: Option<Fuel>,       // Fuel or Fuel Leak: level, leak, fed this round
    pub trainee: Option<Trainee>, // the token row
    pub wind: Option<Wind>,       // Wind: orientation, ring position and values
    pub icy: Option<Icy>,         // rung values, rungs completed, final rating
    pub faults: Option<Faults>,   // hidden and active fault tokens
    pub timer: Option<Duration>,
    pub engine_out: bool, pub stuck_gear: bool, pub late_clearance: bool,
    pub radio_silence: bool,
}
```

`modules.rs` holds the state, the panel changes (`adapt`) and the placement rules (`check`).
The effects sit where the round flow needs them: station effects and per-round steps in
`state.rs`, round structure and weather in `game/round.rs`. Each checks its own option
(`if let Some(fuel) = &mut core.modules.fuel { … }`). Weather comes from the descent profile;
traffic dice and event locations come from the route.
Fault and Radio Silence route events require their corresponding active modules.

`Abilities` lists the abilities in play and what is used up (per round or per pilot per game).
Mastery and Control apply automatically; Synchronisation and Working Together open a
`Window` (§4.4). Working Together retains the interrupted phase and exposes the offered die.

Rules code reports through `Fx` (the engine's `Ctx` plus the event list: `emit`, `private`,
`others`, `roll`). A loss is the error side of `Flow = Result<(), LossReason>`, returned up to
the action that caused it, which then finishes the game.

### 4.4 Phases and actions

```mermaid
stateDiagram-v2
  [*] --> Briefing
  Briefing --> Placement: both seats Ready (round start, roll)
  Placement --> Placement: PlaceDie / Train / UseAbility
  Placement --> Reroll: SpendRetry
  Reroll --> Placement: both seats SubmitReroll
  Placement --> Window: Gear and Flaps dice trigger Synchronisation
  Placement --> Window: Working Together
  Placement --> Stalled: neither pilot can place
  Stalled --> Placement: an ability makes a placement possible
  Stalled --> Window: Working Together
  Stalled --> Briefing: all eligible pilots decline
  Reroll --> Window: Working Together
  Window --> Placement: Traffic die or exchanged dice
  Window --> Reroll: exchange completed
  Placement --> Briefing: last die placed or time up (end of round)
  Placement --> Finished: loss, or end of the final round
  Finished --> [*]
```

- **Briefing is an explicit step.** Both seats submit `Ready` (in any order). On the second
  `Ready` the round starts: collect Retry, route events (traffic dice, a fault), then each seat
  rolls. After a Radio Silence segment the Briefing is skipped (`BriefingSkipped`).
- **Simultaneous steps** (Briefing, Reroll) await every seat that has not submitted
  yet; `Reroll` remembers who places `next` and who is `done`. Placement awaits
  the active seat; a Window awaits the pilot who must respond. Other pilots can also act
  when an out-of-turn ability is available.
- **Turns** go to the partner if they can place a die, else stay with the same pilot. If
  neither can place but abilities remain available, `Stalled` lets eligible pilots use them
  or decline. Otherwise leftover dice are ignored (`NoPlacement`) and the round ends.
- **End of round** is not a phase anyone acts in: it runs after the last placement or stalled
  ability opportunity (or in `on_timeout`), then moves to the next Briefing or finishes.
- **Compound actions** are single actions built with the view's `ActionTree` (die → slot →
  Focus, or the Trainee's die → token slot), so there is no follow-up phase.

```rust
pub enum Action {
    Ready,                                             // end of briefing (both seats)
    DeclineAbility,                                    // decline at a stalled round
    PlaceDie { die: DieId, slot: SlotId, focus: i8 },  // focus = net adjustment, |focus| tokens
    PlaceTraffic { slot: SlotId, focus: i8 },           // Synchronisation's extra die
    ExchangeDie { die: DieId },                         // Working Together response
    Train { die: DieId, token_slot: SlotId },          // die on own Training slot, token on a slot
    SpendRetry,
    SubmitReroll { dice: Vec<DieId> },                 // may be empty
    UseAbility(AbilityUse),                            // Anticipation, Adaptation, Working Together
}
```

Clearing a fault is a `PlaceDie` on the fault's slot, so it needs no action of its own.

### 4.5 Events and hidden information

Events cover the round (`BriefingStarted`, `BriefingSkipped`, `Ready`, `RoundStarted`,
`RoundEnded`, `TimeUp`, `NoPlacement`), dice
(`DiceRolled` and `Rerolled` to the owner only, `RerollCount` to the partner, `DiePlaced`,
`ReserveDrawn`, `DieTurned`, `DieExchanged`), the flight (`TiltChanged`, `SpeedResolved`,
`FinalSpeed`, `Advanced`, `TrafficRolled`, `TrafficCleared`, `Deployed`, `DragChanged`,
`BrakesChanged`, `FocusGained`, `RetryCollected`, `RetrySpent`), modules (`FuelChanged`,
`DialTurned`, `RungCompleted`, `TokenPlaced`, `FaultRevealed`, `FaultCleared`,
`Disabled`), abilities (`AbilitiesDealt`, `AbilityUsed`, `AbilityApplied`, `WindowOpened`,
`SynchronisationRolled`, `SynchronisationDiscarded`), `Left` and `GameOver(Outcome)`.

The engine knows every die. A seat's view hides the partner's unplaced dice values except the
die explicitly offered through Working Together. `Event::reveals_hand()` names the seat whose dice an
event shows, so a hot-seat front end knows which events not to narrate. Event text shows
segments from 1.

**Questions front ends ask the view** (so they never repeat the rules): `targets(die)`,
`focus_choices(die, slot)`, `placements_for(die)` and `value_fits` for where a die may go;
`ability_state(id)` (`Passive`, `Ready`, `Used`); `focus_capacity()`; `disabled(slot)`;
`weather()`.

### 4.6 Takebacks

`reversal` is `Never` for anything that rolls or hides dice: `Ready` (starts the round),
`SubmitReroll`, Anticipation, and placements that trigger Synchronisation, Turbulence, a Low
Visibility reserve die or the next round's roll. Since an unplaceable hand can end the round
early, placements near a Radio Silence event are conservatively irreversible; stalled actions
that might end that round are treated the same way. Other placements, `SpendRetry` and abilities
are `WithConsent`: the partner saw them, so taking one back needs both pilots to agree.

### 4.7 Data files (RON)

Routes, descent profiles and scenarios are external RON files under `data/`, deserialised into
`RouteDef` / `ProfileDef` / `ScenarioDef` at startup. `catalogue.ron` declares the format
version and scenario ordering; `custom/` may add definitions or replace an official definition
with the same ID. Duplicates within either layer and invalid data fail with diagnostics.
`Catalogue` validates the merged data and resolves a scenario into a `Scenario`. Both front ends
use the same loaded catalogue. The checks that need no catalogue are
`Scenario::validate()` (with `Tuning::validate()`); `Core::new` runs them too, so a scenario from
a save or a host is held to the same rules as the external catalogue:

Difficulty tiers are required on scenario definitions, not routes: scenarios sharing a route can
have different difficulty labels.

- IDs are unique per kind (`DataError::Duplicate { kind, id }`) and every reference exists;
  routes and profiles have at least two entries; extra traffic lands on the route.
- Heading windows are non-empty and within ±`max_tilt`; traffic never exceeds the token supply.
- Each Fault or Radio Silence route event requires its corresponding module, and each of those
  modules requires at least one matching route event.
- At most two abilities; clashing modules are rejected (Fuel with Fuel Leak,
  Engine Out with Fuel, Fuel Leak or Wind); reversed Wind requires Wind; Late Clearance
  requires a positive `late_clearance_offset` (default 1) that leaves at least two steps.
- Engine Out requires as many route spaces as remaining altitude spaces, accounting for
  Late Clearance. Each pilot may use all but one of their dice, so at least two dice per
  seat are required.
- Trainee and Icy Runway reject scenarios with too few remaining rounds or usable placements
  for their required tokens, controls, landing equipment and initial traffic. The capacity
  check accounts for the configured dice, rungs and applicable modules; it is a necessary
  condition, not a guarantee of winning.

A test loads every official file independently of user custom files, so invalid official data
fails the tests. Balance values (start drag,
max tilt, fuel, Wind ring values, icy rungs, timer, …) are `Tuning` fields with defaults, checked
for bounds (dice per seat, tilt, dial values, rung faces, timer).

The artwork-derived scenarios and routes use matching airport-based IDs (`KBP-1`, for
example); duplicates are numbered in source-sheet order. A route also records whether its traffic markers are airplanes or
penguins; both have artwork and code-drawn fallback.
The public cockpit view carries the scenario ID for artwork selection; an older view without
that field decodes with an empty ID and uses a generated header. The ID is reconstructed from
the saved scenario configuration when a save or replay starts. The host resolves the scenario
before starting a network game; saves and replays retain the resolved configuration rather
than reading the current files again.

```ron
// data/scenarios/S08.ron
ScenarioDef(
  id: "S08",
  name: "Black Ice",
  tier: Challenging,
  route: "R05",
  profile: "Calm",
  modules: [IcyRunway],
  abilities: 2,
)
```

---

## 5. AI: `glide-path-ai`

Strategies implement `Strategy<GlidePath>` and only see the `CockpitView`. The crate exports
`ais()` (the catalogue: Random, then Steady) and `default_ai()` (Steady, also the substitute for
a departed network player).

- **Random** picks any legal action.
- **Steady** (`Heuristic`) scores every legal action and plays the best, breaking ties with its
  own seeded RNG (the engine's `GameRng`, ChaCha8, so a seed plays the same everywhere). A placement scores its effect now plus the best use of the dice left in hand,
  judged on the view *after* the placement (traffic cleared, drag changed, rung completed, …).
  The open controls must get dice; leftover dice go to distinct slots. For the first die of a
  pair (Attitude, Thrust, an icy rung) it assumes the partner plays the best of the dice they
  hold, drawn at random. It also weighs budget pressure (duties left per spare die to come),
  drag cost while the route still needs speed, pace, fuel, and landing conditions in the final
  round.
- **Weights.** What Steady values is a `Weights` struct. `Weights::for_modules` picks a tuned set
  from the active modules: `ICY` (Icy Runway), `FUEL` (Fuel, Fuel Leak, Late Clearance) or
  `DEFAULT`. `Heuristic::with_weights` fixes a set.
- **Whole games.** `play(scenario, seed, pilots)` plays a game to its end with game time standing
  still (the Timer never runs out) and returns the finished engine; `in_parallel(jobs, work)`
  spreads jobs over the cores, each worker taking the next job when free, and reports a worker's
  panic. Tests and tools use them.
- **Tools** (examples, release builds): `survey [games] [scenario...]` plays Steady on every
  scenario and tallies how the games end (Timer scenarios run untimed); `tune <icy|fuel|default>
  [games] [passes]` tunes a set by coordinate search, then checks it on seeds it was not tuned on.

The AI predicts its options with the rules' own arithmetic, exported by the rules crate
(`tilt_change`, `thrust_speed`, `speed_to_advance`, `feathers`, `comms_reach`, `leak_burn`,
`Route::check_advance`, `Icy::complete`, …), the same functions the engine resolves with. Front
ends ask the view where a die may go (`targets`, `focus_choices`, `placements_for`) and where
each ability stands (`ability_state`). The AI never reads the partner's dice.

---

## 6. Front ends

**`glide-path-app`** (the `glide-path` binary). With the default `bevy` feature it opens the
window; `--ui cli` runs in the terminal (the default without the feature). The menus, setup and
saves are shared; each front end lives under `ui/`.

The terminal front end (`ui/cli`):

- **Menus** with `tabletop-menu`: fly at this computer (scenario, each seat a person or a
  computer pilot, abilities), host a game (seat, port, departure policy, takebacks), join a
  game, continue a saved or hosted game, saved games, options (computer speed).
- **Setup** with `tabletop-table`: `Pending` for the background setup, `Online` for hosting and
  joining, `SaveList` for saves, `default_ai()` as the substitute for departed players. The save
  folder is found once; if there is none, the main menu says saving is off. Resuming a save
  whose computer pilot no longer exists says who flies instead.
- **Play** with `Table` and `Model`: the view is rendered as text (route, stations, modules,
  abilities), the actions are offered one choice at a time from the `ActionTree`, events are
  narrated. In hot-seat play a "pass the device" screen comes between seats (the game is paused
  meanwhile, so the Timer doesn't run), and private dice events are not narrated.
  Computer-only games can be watched.

Play logic both front ends share (who acts, hot-seat hand-overs, narration, building an
action step by step) lives in `flight.rs`.

The window (`ui/bevy_ui`, Bevy UI):

- **Screens:** the menus (with a card for the selected scenario), the waiting screen while a
  game is set up, and the play screen. The play screen shows the drawn cockpit (F2: the text
  one), what to do now, and the narration. Overlays cover it for the hot-seat hand-over, the
  game menu (Esc) and saving. After the game, a win or loss card and the after-game menu.
- **The scene** (`ui/art.rs`, `ui/layout.rs`, `ui/scene/`) is plain Rust, tested without a
  window.
  - Art keys name every kind of drawing. A layout gives the anchors of each board: the
    route, descent, panel, instruments, hand, and modules.
  - The elements are built from the view and the acting seat's choices. Each has an art
    key, a text, a look, an anchor, a click and a hover hint.
  - Every choice is a click on an element or a prompt button. A test plays every scenario
    and checks that the folded choice list is never the only way.
- **Drawing** (`draw.rs`): every art key has a code-drawn look (an exhaustive `match`).
  - Skins use conventional image paths (`ui/asset_paths.rs`) and metadata in `skin.ron`
    (`ui/skin.rs`). Route and scenario artwork is keyed independently by rules ID.
    Illustrated boards and sliding tracks use validated reference-canvas geometry from the
    same skin as their images. Each track is fitted and clipped to its resolved opening;
    track IDs and row counts must match, and optional printed-profile metadata can impose
    additional compatibility checks.
  - The skin is read from the external assets folder. The font is built into the binary.
- **Motion** (`ui/motion.rs`, `animate.rs`): each new scene is compared with the last one the
  same pilot saw. The plane slides, the needle turns, dice roll and drop in, and traffic
  comes and goes. The UI scales with the window.
- See [gui.md](gui.md) for the details, the skin format and adding a new
  module.

---

## 7. Error handling under the strict lints

- No `unwrap`/`expect`/`panic`/indexing: use `get()`/`get_mut()` returning `Option`, then
  convert to `RuleError::Internal` (a bug in our own code) or a user-facing error.
- Rules errors are user-facing; the engine wraps them in `EngineError::Rules`.
- Channel disconnects mean "session closed", never a panic.

---

## 8. Testing

| Level | Where | What |
|---|---|---|
| Unit | `glide-path-rules` (`state.rs`, `panel.rs`, `game/tests.rs`, `module_tests.rs`, `ability_tests.rs`, …) | Build a `Core` or a game with chosen dice, place, assert state and events. No reliance on seeds. The helpers (`placing`, `act`, `put`, `has`, seats) are in `testing.rs`. |
| Data | `data/tests.rs` | Every bundled file parses, validates and resolves into a scenario that starts; a table of broken catalogues and broken scenarios is rejected, by bundled-data checks and by `Core::new` alike; every module, route and profile (and extra traffic) is used by some scenario. |
| Conformance | `glide-path-rules/tests/conformance.rs` | `random_play_saved` and `network_play` with `walked`: every offered action is accepted, games never stall, replays rebuild every view, network clients end with the host's view, no view or event leaks the partner's dice. Golden games: a fixed pilot plays every scenario from a fixed seed and must end the same way. |
| AI | `glide-path-ai/tests` | Every AI finishes every scenario without a refused action; Steady lands far more often than Random over fixed seeds. `in_parallel` keeps job order and reports panics. |
| Front end | `glide-path-app` | Menus reach the right launch settings (and refuse the same ability twice); local and hosted games run to the end; a saved game resumes with the same view; seats and pilots round-trip through saves; `next_actor` and typed commands. The scene: every element sits on an anchor, every choice has a click or a prompt in every scenario, modules and abilities show, layouts do not overlap. Skins: the bundled one is valid and its plates cover every scenario. Motion and the debrief. |

---

## 9. Dependencies

| Crate | Used by | Why |
|---|---|---|
| `tabletop-*` | all | The engine (git dependencies, patched to `../rust_tabletop` during development). |
| `rand` | rules, ai, app | Rolling dice with the engine's `GameRng`; AI tie-breaks. |
| `serde` (+ derive) | rules | Saves, replays, network, data files. |
| `ron` | rules | Data files. |
| `thiserror` | rules | Error enums. |
| `clap` (+ derive) | app | The `--ui` argument. |
| `serde`, `ron` | app | The skin file. |
| `bevy` | app (optional, default feature) | The window: UI, PNG images, clipboard. |

---

## 10. Status

Done: the engine (in `rust_tabletop`); the full rules with every module and ability; the
terminal front end with local, hot-seat and network play and saves; the Random and Steady
computer pilots; a code review and its fixes; scenario balancing against the Steady pilot;
the graphical front end ([gui.md](gui.md)) with a separately distributed default skin and
code-drawn fallback.
Open: default skin distribution, sound, and whether to move the generic Bevy menu into
`rust_tabletop`. Engine changes Glide Path needs go into `rust_tabletop`, with tests there.

---

## 11. Decisions

1. Generic crates are named `tabletop-*` and live in their own repo, with Tic-Tac-Toe and
   Counterplay as examples.
2. Data files use **RON** (maps naturally onto Rust enums and tuples).
3. The Briefing is an **explicit `Ready` step** for both seats. Route events (traffic dice,
   faults) happen after it, as in the rules.
4. A seat leaving for good loses the game (`LossReason::CrewLeft`), unless the host's departure
   policy hands it to the computer.
5. Takebacks follow §4.6: placements with consent, anything that rolls or reveals never.
6. Modules are a **struct of options** read by the round flow, not a hook trait: there are few
   of them, they interact (Engine Out with Low Visibility, faults with stations), and plain data
   keeps the state serialisable and visible in the views.
7. Rules clarifications are recorded in [rules.md](rules.md) §10.4.
