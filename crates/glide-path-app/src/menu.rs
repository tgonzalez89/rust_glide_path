//! The menus: settings, screens, and turning settings into a [`Launch`].

use std::time::Duration;

use glide_path_ai::ais;
use glide_path_rules::{AbilityId, Catalogue, Scenario, ScenarioInfo, Seat, SeatMap};
use tabletop_menu::text::{default_name, parse_name, sentence};
use tabletop_menu::{ItemKind, Menu, MenuItem, MenuSpec};
use tabletop_net::address;
use tabletop_table::SaveList;

use crate::saves;
use crate::setup::{Launch, LeavePolicy, Pilot};

/// Ways to start a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GameKind {
    /// Both seats at this computer.
    Local,
    /// Host a network game.
    Host,
    /// Join a network game.
    Join,
}

/// The menu screens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Screen {
    /// First screen.
    Main,
    /// A flight at this computer.
    Local,
    /// Hosting setup.
    Host,
    /// Joining setup.
    Join,
    /// Game options.
    Options,
    /// Shown when a game ends.
    AfterGame,
    /// Saved games, to load.
    Saves,
    /// Saved games, to delete.
    DeleteSaves,
}

/// The editable values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    /// Which scenario.
    Scenario,
    /// Who flies as Captain.
    Captain,
    /// Who flies as First Officer.
    FirstOfficer,
    /// The host's seat.
    HostSeat,
    /// The first special ability (when the scenario has one).
    FirstAbility,
    /// The second special ability (when the scenario has two).
    SecondAbility,
    /// Pause before computer moves.
    AiSpeed,
    /// Graphical artwork selection.
    Skin,
    /// What happens when the other pilot leaves.
    Leave,
    /// Whether hosted games allow takebacks.
    Takebacks,
    /// TCP port.
    Port,
    /// Host address to join.
    Address,
    /// Your name, for hosts.
    Name,
}

/// What the menu asks the front end to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuAction {
    /// Start a game with the current settings.
    Start(GameKind),
    /// Go on with the newest unfinished save.
    Continue,
    /// Go on with the saved hosted game.
    ContinueHosted,
    /// Go on with save number `n` of the list.
    Load(usize),
    /// Delete save number `n` of the list.
    Delete(usize),
    /// Exit the program.
    Quit,
}

/// What the front end should do after a menu action.
#[derive(Debug)]
pub(crate) enum Act {
    /// Start (or resume) a game.
    Start(Launch, GameKind),
    /// Show this message and stay in the menu.
    Message(String),
    /// Exit the program.
    Quit,
}

const AI_SPEEDS: [(u64, &str); 4] = [
    (0, "Instant"),
    (300, "Fast"),
    (800, "Normal"),
    (1500, "Slow"),
];

/// The default TCP port.
const DEFAULT_PORT: u16 = 47323;

/// The selected scenario, for its card on the setup screen.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    not(any(feature = "bevy", test)),
    expect(dead_code, reason = "only the Bevy menus show it")
)]
pub(crate) struct Briefing {
    pub(crate) info: ScenarioInfo,
    /// The route's name and length in segments.
    pub(crate) route: Option<(String, usize)>,
    /// The descent's name and length in steps.
    pub(crate) descent: Option<(String, usize)>,
}

/// Everything the menus edit (always valid).
#[derive(Debug, Clone)]
pub(crate) struct Settings {
    /// The loaded data, or why it failed to load.
    catalogue: Result<Catalogue, String>,
    /// The scenarios that can be played.
    scenarios: Vec<ScenarioInfo>,
    /// Index into `scenarios`.
    scenario: usize,
    /// Index into [`pilot_options`] for each seat.
    pilots: SeatMap<usize>,
    /// The host's seat.
    host_seat: Seat,
    /// Picked abilities: 0 is random, `n` is [`AbilityId::ALL`]`[n - 1]`.
    abilities: [usize; 2],
    ai_speed: usize,
    /// Index into [`LeavePolicy::ALL`].
    leave: usize,
    /// Hosted games allow takebacks (if the other pilot agrees).
    takebacks: bool,
    port: u16,
    address: String,
    /// Your name, for hosts.
    name: String,
}

#[cfg(test)]
impl Default for Settings {
    fn default() -> Self {
        Self::from_catalogue(
            Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
                .map_err(|error| error.to_string()),
        )
    }
}

impl Settings {
    fn from_catalogue(catalogue: Result<Catalogue, String>) -> Self {
        let scenarios = catalogue.as_ref().map_or_else(
            |_| Vec::new(),
            |c| {
                c.scenarios()
                    .into_iter()
                    .filter(|s| s.unsupported.is_none())
                    .collect()
            },
        );
        Self {
            catalogue,
            scenarios,
            scenario: 0,
            pilots: SeatMap {
                captain: 0,
                // The default computer pilot (options: a person, then each computer pilot).
                first_officer: 1 + ais()
                    .iter()
                    .position(|ai| ai.id == glide_path_ai::default_ai().id)
                    .unwrap_or(0),
            },
            host_seat: Seat::Captain,
            abilities: [0; 2],
            ai_speed: 2,
            leave: 0,
            takebacks: true,
            port: DEFAULT_PORT,
            address: "127.0.0.1".to_owned(),
            name: default_name(),
        }
    }
}

/// Who may fly a seat: a person, then each computer pilot.
fn pilot_options() -> Vec<Pilot> {
    std::iter::once(Pilot::Human)
        .chain(ais().iter().map(|ai| Pilot::Computer(ai.id)))
        .collect()
}

/// "S05 Mountain Gusts (Challenging: Wind)".
fn scenario_label(info: &ScenarioInfo) -> String {
    let modules: Vec<String> = info
        .modules
        .iter()
        .map(|m| {
            if *m == glide_path_rules::ModuleTag::Wind && info.wind_reverse {
                "Wind (reversed)".to_owned()
            } else {
                format!("{m:?}")
            }
        })
        .collect();
    if modules.is_empty() {
        format!("{} {} ({})", info.id, info.name, info.tier)
    } else {
        format!(
            "{} {} ({}: {})",
            info.id,
            info.name,
            info.tier,
            modules.join(", ")
        )
    }
}

fn pilot_label(pilot: Pilot) -> String {
    match pilot {
        Pilot::Human => "Person".to_owned(),
        Pilot::Computer(id) => {
            let name = ais().iter().find(|ai| ai.id == id).map_or(id, |ai| ai.name);
            format!("Computer ({name})")
        }
    }
}

impl Settings {
    fn delay(&self) -> Duration {
        Duration::from_millis(AI_SPEEDS.get(self.ai_speed).map_or(800, |(ms, _)| *ms))
    }

    fn pilots(&self) -> SeatMap<Pilot> {
        let options = pilot_options();
        let pilot = |index: usize| options.get(index).copied().unwrap_or(Pilot::Human);
        SeatMap {
            captain: pilot(self.pilots.captain),
            first_officer: pilot(self.pilots.first_officer),
        }
    }

    fn scenario(&self) -> Result<Scenario, String> {
        let catalogue = self.catalogue.as_ref().map_err(Clone::clone)?;
        let info = self
            .scenarios
            .get(self.scenario)
            .ok_or("There is no playable scenario.")?;
        let mut scenario = catalogue.scenario(&info.id).map_err(|e| e.to_string())?;
        scenario.chosen = self
            .abilities
            .iter()
            .take(usize::from(scenario.abilities))
            .filter_map(|pick| pick.checked_sub(1))
            .filter_map(|index| AbilityId::ALL.get(index).copied())
            .collect();
        if let [first, second] = scenario.chosen.as_slice()
            && first == second
        {
            return Err("Pick two different abilities (or Random).".to_owned());
        }
        Ok(scenario)
    }

    /// What the scenario card shows for the selected scenario (`None` if there is no playable
    /// scenario).
    #[cfg_attr(
        not(any(feature = "bevy", test)),
        expect(dead_code, reason = "only the Bevy menus show it")
    )]
    pub(crate) fn briefing(&self) -> Option<Briefing> {
        let info = self.scenarios.get(self.scenario)?;
        let scenario = self
            .catalogue
            .as_ref()
            .ok()
            .and_then(|c| c.scenario(&info.id).ok());
        Some(Briefing {
            info: info.clone(),
            route: scenario
                .as_ref()
                .map(|s| (s.route.name.clone(), s.route.segments.len())),
            descent: scenario.map(|s| (s.descent.name, s.descent.steps.len())),
        })
    }

    /// How many abilities the selected scenario has.
    fn ability_count(&self) -> u8 {
        self.scenarios.get(self.scenario).map_or(0, |s| s.abilities)
    }

    /// Build the launch request for `kind`.
    ///
    /// # Errors
    ///
    /// Returns a message if the scenario cannot be played.
    pub(crate) fn launch(&self, kind: GameKind) -> Result<Launch, String> {
        let delay = self.delay();
        Ok(match kind {
            GameKind::Local => Launch::Local {
                scenario: Box::new(self.scenario()?),
                pilots: self.pilots(),
                seed: rand::random(),
                delay,
            },
            GameKind::Host => Launch::Host {
                scenario: Box::new(self.scenario()?),
                seat: self.host_seat,
                port: self.port,
                seed: rand::random(),
                delay,
                leave: LeavePolicy::at(self.leave),
                takebacks: self.takebacks,
            },
            GameKind::Join => Launch::Join {
                address: self.address.clone(),
                port: self.port,
                name: self.name.clone(),
            },
        })
    }
}

/// The menu definition: settings plus what the after-game screen should say.
#[derive(Debug)]
#[cfg_attr(test, derive(Default))]
pub(crate) struct GpMenu {
    /// The current settings.
    pub(crate) settings: Settings,
    last_game: Option<GameKind>,
    last_result: String,
    /// Saved games.
    saves: SaveList,
    skin_choices: Option<(Vec<String>, usize)>,
}

impl GpMenu {
    /// The menu, on the main screen.
    #[cfg(test)]
    pub(crate) fn new_menu() -> Menu<Self> {
        Menu::new(Self::default(), Screen::Main)
    }

    pub(crate) fn with_catalogue(catalogue: Catalogue) -> Menu<Self> {
        Menu::new(
            Self {
                settings: Settings::from_catalogue(Ok(catalogue)),
                last_game: None,
                last_result: String::new(),
                saves: SaveList::default(),
                skin_choices: None,
            },
            Screen::Main,
        )
    }

    #[cfg(feature = "bevy")]
    pub(crate) fn set_skins(&mut self, names: &[String], selected: Option<&str>) {
        let selected = selected
            .and_then(|name| names.iter().position(|candidate| candidate == name))
            .map_or(0, |index| index + 1);
        self.skin_choices = Some((names.to_vec(), selected));
    }

    #[cfg(feature = "bevy")]
    pub(crate) fn selected_skin(&self) -> Option<&str> {
        let (names, selected) = self.skin_choices.as_ref()?;
        selected
            .checked_sub(1)
            .and_then(|index| names.get(index))
            .map(String::as_str)
    }

    /// Read the list of saved games again.
    pub(crate) fn refresh_saves(&mut self) {
        self.saves.refresh(saves::dir());
    }

    fn load_hosted(&self) -> Act {
        match self.saves.load_hosted() {
            Ok(file) => Act::Start(
                Launch::ResumeHosted {
                    file: Box::new(file),
                    port: self.settings.port,
                    delay: self.settings.delay(),
                    leave: LeavePolicy::at(self.settings.leave),
                    takebacks: self.settings.takebacks,
                },
                GameKind::Host,
            ),
            Err(message) => Act::Message(message),
        }
    }

    /// Carry out `action`: what is left for the front end to do.
    pub(crate) fn act(&mut self, action: MenuAction) -> Act {
        match action {
            MenuAction::Start(kind) => match self.settings.launch(kind) {
                Ok(launch) => Act::Start(launch, kind),
                Err(message) => Act::Message(message),
            },
            MenuAction::Continue => match self.saves.latest() {
                Some((index, _)) => self.load(index),
                None => Act::Message("There is no game to continue.".to_owned()),
            },
            MenuAction::ContinueHosted => self.load_hosted(),
            MenuAction::Load(index) => self.load(index),
            MenuAction::Delete(index) => Act::Message(self.saves.delete(index)),
            MenuAction::Quit => Act::Quit,
        }
    }

    fn load(&self, index: usize) -> Act {
        match self.saves.load(index) {
            Ok(file) => Act::Start(
                Launch::Resume {
                    file: Box::new(file),
                    delay: self.settings.delay(),
                },
                GameKind::Local,
            ),
            Err(message) => Act::Message(message),
        }
    }

    /// Remember how the last game ended, for the after-game screen.
    pub(crate) fn finish(&mut self, kind: GameKind, result: String) {
        self.last_game = Some(kind);
        self.last_result = result;
    }

    fn choice(label: &str, field: Field, options: Vec<String>, selected: usize) -> MenuItem<Self> {
        MenuItem::new(
            label,
            ItemKind::Choice {
                field,
                options,
                selected,
            },
        )
    }

    fn text(label: &str, field: Field, value: String) -> MenuItem<Self> {
        MenuItem::new(label, ItemKind::Text { field, value })
    }

    fn scenario_item(&self) -> MenuItem<Self> {
        Self::choice(
            "Scenario",
            Field::Scenario,
            self.settings.scenarios.iter().map(scenario_label).collect(),
            self.settings.scenario,
        )
    }

    /// The first screen.
    fn main_items(&self) -> Vec<MenuItem<Self>> {
        let mut items: Vec<MenuItem<Self>> = self.continue_item().into_iter().collect();
        items.push(MenuItem::new(
            "Fly at this computer",
            ItemKind::Open(Screen::Local),
        ));
        if let Some(entry) = self.saves.hosted() {
            items.push(MenuItem::new(
                format!("Continue hosted game: {}", entry.label()),
                ItemKind::Action(MenuAction::ContinueHosted),
            ));
        }
        items.push(MenuItem::new("Host a game", ItemKind::Open(Screen::Host)));
        items.push(MenuItem::new("Join a game", ItemKind::Open(Screen::Join)));
        items.push(MenuItem::new("Options", ItemKind::Open(Screen::Options)));
        if !self.saves.saves().is_empty() {
            items.push(MenuItem::new("Saved games", ItemKind::Open(Screen::Saves)));
        }
        items.push(MenuItem::new("Quit", ItemKind::Action(MenuAction::Quit)));
        items
    }

    /// The local game screen.
    fn local_items(&self) -> Vec<MenuItem<Self>> {
        let s = &self.settings;
        let labels: Vec<String> = pilot_options().into_iter().map(pilot_label).collect();
        vec![
            self.scenario_item(),
            Self::choice("Captain", Field::Captain, labels.clone(), s.pilots.captain),
            Self::choice(
                "First Officer",
                Field::FirstOfficer,
                labels,
                s.pilots.first_officer,
            ),
        ]
        .into_iter()
        .chain(self.ability_items())
        .chain([
            MenuItem::new(
                "Take off",
                ItemKind::Action(MenuAction::Start(GameKind::Local)),
            ),
            MenuItem::new("Back", ItemKind::Back),
        ])
        .collect()
    }

    /// One choice per ability the scenario has: random, or a given one.
    fn ability_items(&self) -> Vec<MenuItem<Self>> {
        let options: Vec<String> = std::iter::once("Random".to_owned())
            .chain(
                AbilityId::ALL
                    .iter()
                    .map(|a| format!("{a}: {}", a.summary())),
            )
            .collect();
        [
            ("Ability", Field::FirstAbility),
            ("Second ability", Field::SecondAbility),
        ]
        .into_iter()
        .zip(self.settings.abilities)
        .take(usize::from(self.settings.ability_count()))
        .map(|((label, field), selected)| Self::choice(label, field, options.clone(), selected))
        .collect()
    }

    /// The hosting screen.
    fn host_items(&self) -> Vec<MenuItem<Self>> {
        let s = &self.settings;
        vec![
            self.scenario_item(),
            Self::choice(
                "Your seat",
                Field::HostSeat,
                vec!["Captain".to_owned(), "First Officer".to_owned()],
                usize::from(s.host_seat == Seat::FirstOfficer),
            ),
            Self::text("Port", Field::Port, s.port.to_string()),
            Self::choice(
                "If the other pilot leaves",
                Field::Leave,
                LeavePolicy::ALL
                    .iter()
                    .map(|(_, l)| (*l).to_owned())
                    .collect(),
                s.leave,
            ),
            Self::choice(
                "Takebacks",
                Field::Takebacks,
                vec!["Off".to_owned(), "If the other pilot agrees".to_owned()],
                usize::from(s.takebacks),
            ),
        ]
        .into_iter()
        .chain(self.ability_items())
        .chain([
            MenuItem::new(
                "Start hosting",
                ItemKind::Action(MenuAction::Start(GameKind::Host)),
            ),
            MenuItem::new("Back", ItemKind::Back),
        ])
        .collect()
    }

    /// The saved games, each to load (or delete).
    fn save_items(&self, deleting: bool) -> Vec<MenuItem<Self>> {
        let mut items: Vec<MenuItem<Self>> = self
            .saves
            .saves()
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                let action = if deleting {
                    MenuAction::Delete(index)
                } else {
                    MenuAction::Load(index)
                };
                MenuItem::new(entry.label(), ItemKind::Action(action))
            })
            .collect();
        if !deleting && !self.saves.saves().is_empty() {
            items.push(MenuItem::new(
                "Delete a saved game",
                ItemKind::Open(Screen::DeleteSaves),
            ));
        }
        items.push(MenuItem::new("Back", ItemKind::Back));
        items
    }

    /// "Continue: ..." if there is an unfinished save.
    fn continue_item(&self) -> Option<MenuItem<Self>> {
        self.saves.latest().map(|(_, entry)| {
            MenuItem::new(
                format!("Continue: {}", entry.label()),
                ItemKind::Action(MenuAction::Continue),
            )
        })
    }
}

impl MenuSpec for GpMenu {
    type Screen = Screen;
    type Field = Field;
    type Action = MenuAction;

    fn title(&self, screen: Screen) -> String {
        match screen {
            Screen::Main => match (&self.settings.catalogue, saves::problem()) {
                (Err(error), _) => format!("Glide Path (game data failed to load: {error})"),
                (Ok(_), Some(problem)) => format!("Glide Path ({problem})"),
                (Ok(_), None) => "Glide Path".to_owned(),
            },
            Screen::Local => "Fly at this computer".to_owned(),
            Screen::Host => "Host a game".to_owned(),
            Screen::Join => "Join a game".to_owned(),
            Screen::Options => "Options".to_owned(),
            Screen::AfterGame => self.last_result.clone(),
            Screen::Saves => "Saved games".to_owned(),
            Screen::DeleteSaves => "Delete a saved game".to_owned(),
        }
    }

    fn items(&self, screen: Screen) -> Vec<MenuItem<Self>> {
        let s = &self.settings;
        match screen {
            Screen::Main => self.main_items(),
            Screen::Local => self.local_items(),
            Screen::Saves => self.save_items(false),
            Screen::DeleteSaves => self.save_items(true),
            Screen::Host => self.host_items(),
            Screen::Join => vec![
                Self::text("Your name", Field::Name, s.name.clone()),
                Self::text("Address", Field::Address, s.address.clone()),
                Self::text("Port", Field::Port, s.port.to_string()),
                MenuItem::new(
                    "Connect",
                    ItemKind::Action(MenuAction::Start(GameKind::Join)),
                ),
                MenuItem::new("Back", ItemKind::Back),
            ],
            Screen::Options => {
                let mut items = vec![Self::choice(
                    "Computer speed",
                    Field::AiSpeed,
                    AI_SPEEDS.iter().map(|(_, l)| (*l).to_owned()).collect(),
                    s.ai_speed,
                )];
                if let Some((names, selected)) = &self.skin_choices {
                    let options = std::iter::once("None (code-drawn)".to_owned())
                        .chain(names.iter().cloned())
                        .collect();
                    items.push(Self::choice("Skin", Field::Skin, options, *selected));
                }
                items.push(MenuItem::new("Back", ItemKind::Back));
                items
            }
            Screen::AfterGame => {
                let mut items = Vec::new();
                if let Some(kind) = self.last_game {
                    items.push(MenuItem::new(
                        "Fly again",
                        ItemKind::Action(MenuAction::Start(kind)),
                    ));
                }
                items.push(MenuItem::new("Main menu", ItemKind::Home));
                items.push(MenuItem::new("Quit", ItemKind::Action(MenuAction::Quit)));
                items
            }
        }
    }

    fn choose(&mut self, field: Field, option: usize) {
        let pilots = pilot_options().len();
        let s = &mut self.settings;
        match field {
            Field::Scenario if option < s.scenarios.len() => s.scenario = option,
            Field::Captain if option < pilots => s.pilots.captain = option,
            Field::FirstOfficer if option < pilots => s.pilots.first_officer = option,
            Field::FirstAbility if option <= AbilityId::ALL.len() => {
                let [_, second] = s.abilities;
                s.abilities = [option, second];
            }
            Field::SecondAbility if option <= AbilityId::ALL.len() => {
                let [first, _] = s.abilities;
                s.abilities = [first, option];
            }
            Field::HostSeat if option < 2 => {
                s.host_seat = if option == 0 {
                    Seat::Captain
                } else {
                    Seat::FirstOfficer
                };
            }
            Field::AiSpeed if option < AI_SPEEDS.len() => s.ai_speed = option,
            Field::Skin => {
                if let Some((names, selected)) = &mut self.skin_choices
                    && option <= names.len()
                {
                    *selected = option;
                }
            }
            Field::Leave if option < LeavePolicy::ALL.len() => s.leave = option,
            Field::Takebacks if option < 2 => s.takebacks = option == 1,
            _ => {}
        }
    }

    fn check_text(&self, field: Field, value: &str) -> Result<(), String> {
        match field {
            Field::Port => address::parse_port(value).map(drop).map_err(sentence),
            Field::Address => address::parse_host(value).map(drop).map_err(sentence),
            Field::Name => parse_name(value).map(drop),
            _ => Err("not a text field".to_owned()),
        }
    }

    fn set_text(&mut self, field: Field, value: &str) -> Result<(), String> {
        let s = &mut self.settings;
        match field {
            Field::Port => match address::parse_port(value) {
                Ok(port) => {
                    s.port = port;
                    Ok(())
                }
                Err(error) => Err(format!("{}; kept {}.", sentence(error), s.port)),
            },
            Field::Address => match address::parse_host(value) {
                Ok(host) => {
                    s.address = host;
                    Ok(())
                }
                Err(error) => Err(format!("{}; kept {}.", sentence(error), s.address)),
            },
            Field::Name => match parse_name(value) {
                Ok(name) => {
                    s.name = name;
                    Ok(())
                }
                Err(error) => Err(format!("{error}; kept {}.", s.name)),
            },
            _ => Err("not a text field".to_owned()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tabletop_menu::MenuInput;

    /// Main screen item numbers with no saves.
    const LOCAL: usize = 0;
    const HOST: usize = 1;

    #[test]
    fn the_bundled_scenarios_are_offered() {
        let menu = GpMenu::new_menu();
        assert!(menu.spec().settings.catalogue.is_ok());
        assert_ne!(menu.spec().settings.scenarios.len(), 0);
    }

    #[test]
    fn injected_catalogue_is_used_for_the_menu_and_launch() -> Result<(), Box<dyn std::error::Error>>
    {
        let route =
            ron::from_str(r#"RouteDef(id: "CUSTOM-R", name: "Custom route", segments: [(), ()])"#)?;
        let profile = ron::from_str(
            r#"ProfileDef(id: "CUSTOM-P", name: "Custom profile", steps: [(altitude: 1000, first: Captain), (altitude: 0, first: FirstOfficer)])"#,
        )?;
        let scenario = ron::from_str(
            r#"ScenarioDef(id: "CUSTOM-S", name: "Custom scenario", tier: Expert, route: "CUSTOM-R", profile: "CUSTOM-P")"#,
        )?;
        let menu =
            GpMenu::with_catalogue(Catalogue::new(vec![route], vec![profile], vec![scenario])?);
        assert_eq!(
            menu.spec()
                .settings
                .scenarios
                .first()
                .map(|info| info.id.as_str()),
            Some("CUSTOM-S")
        );
        let Launch::Local { scenario, .. } = menu.spec().settings.launch(GameKind::Local)? else {
            return Err("expected a local game".into());
        };
        assert_eq!(scenario.route.id, "CUSTOM-R");
        assert_eq!(scenario.descent.id, "CUSTOM-P");
        Ok(())
    }

    #[test]
    fn pilots_reach_the_launch() -> Result<(), String> {
        let mut menu = GpMenu::new_menu();
        menu.handle(MenuInput::Activate(LOCAL));
        menu.handle(MenuInput::Choose { item: 0, option: 2 }); // third scenario
        menu.handle(MenuInput::Choose { item: 1, option: 1 }); // computer captain
        menu.handle(MenuInput::Choose { item: 2, option: 0 }); // person as FO
        let Launch::Local {
            scenario, pilots, ..
        } = menu.spec().settings.launch(GameKind::Local)?
        else {
            return Err("expected a local game".to_owned());
        };
        assert_eq!(scenario.id, "S02");
        assert_eq!(pilots.captain, Pilot::Computer("random"));
        assert_eq!(pilots.first_officer, Pilot::Human);
        Ok(())
    }

    #[test]
    fn the_host_picks_a_seat() -> Result<(), String> {
        let mut menu = GpMenu::new_menu();
        menu.handle(MenuInput::Activate(HOST));
        menu.handle(MenuInput::Choose { item: 1, option: 1 });
        let Launch::Host { seat, .. } = menu.spec().settings.launch(GameKind::Host)? else {
            return Err("expected a hosted game".to_owned());
        };
        assert_eq!(seat, Seat::FirstOfficer);
        Ok(())
    }

    #[test]
    fn picked_abilities_reach_the_scenario() -> Result<(), String> {
        let mut menu = GpMenu::new_menu();
        menu.handle(MenuInput::Activate(LOCAL));
        // S00 has no abilities, so no ability item: Take off follows the pilots.
        assert_eq!(menu.spec().items(Screen::Local).len(), 5);
        menu.handle(MenuInput::Choose { item: 0, option: 4 }); // S04: one ability
        assert_eq!(menu.spec().items(Screen::Local).len(), 6);
        menu.handle(MenuInput::Choose { item: 3, option: 2 }); // Adaptation
        let Launch::Local { scenario, .. } = menu.spec().settings.launch(GameKind::Local)? else {
            return Err("expected a local game".to_owned());
        };
        assert_eq!(scenario.id, "S04");
        assert_eq!(scenario.chosen, vec![AbilityId::Adaptation]);
        Ok(())
    }

    #[test]
    fn the_briefing_describes_the_selected_scenario() -> Result<(), String> {
        let mut settings = GpMenu::new_menu().spec().settings.clone();
        let briefing = settings.briefing().ok_or("no briefing")?;
        assert_eq!(briefing.info.id, "S00");
        assert_eq!(briefing.route, Some(("R00 (Yulmere Field)".to_owned(), 7)));
        assert!(
            briefing
                .descent
                .is_some_and(|(name, steps)| name == "Calm" && steps > 0)
        );
        settings.scenarios.clear();
        assert_eq!(settings.briefing(), None);
        Ok(())
    }

    #[test]
    fn the_same_ability_twice_is_refused() -> Result<(), String> {
        let mut settings = GpMenu::new_menu().spec().settings.clone();
        settings.scenario = settings
            .scenarios
            .iter()
            .position(|s| s.abilities >= 2)
            .ok_or("no scenario has two abilities")?;
        settings.abilities = [3, 3];
        assert_eq!(
            settings.scenario().map(|s| s.id),
            Err("Pick two different abilities (or Random).".to_owned())
        );
        settings.abilities = [3, 4];
        assert_eq!(settings.scenario()?.chosen.len(), 2);
        settings.abilities = [0, 0];
        assert_eq!(settings.scenario()?.chosen, Vec::new());
        Ok(())
    }
}
