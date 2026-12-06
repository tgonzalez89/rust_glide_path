//! External catalogue files and custom overrides.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::{Catalogue, DataError, ProfileDef, RouteDef, ScenarioDef};

const DATA_VERSION: u32 = 1;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Metadata {
    version: u32,
    #[serde(default)]
    scenario_order: Vec<String>,
}

trait Definition {
    fn id(&self) -> &str;
}

impl Definition for RouteDef {
    fn id(&self) -> &str {
        &self.id
    }
}

impl Definition for ProfileDef {
    fn id(&self) -> &str {
        &self.id
    }
}

impl Definition for ScenarioDef {
    fn id(&self) -> &str {
        &self.id
    }
}

impl Catalogue {
    /// Load the official catalogue and optional `custom` overrides from `root`.
    ///
    /// # Errors
    ///
    /// Returns an error for inaccessible, malformed, incompatible, duplicate or invalid data.
    pub fn load(root: impl AsRef<Path>) -> Result<Self, DataError> {
        Self::load_layers(root.as_ref(), true)
    }

    /// Load the official definitions without the optional custom layer.
    ///
    /// # Errors
    ///
    /// Returns an error for inaccessible, malformed, incompatible, duplicate or invalid data.
    pub fn load_official(root: impl AsRef<Path>) -> Result<Self, DataError> {
        Self::load_layers(root.as_ref(), false)
    }

    fn load_layers(root: &Path, include_custom: bool) -> Result<Self, DataError> {
        let metadata_path = root.join("catalogue.ron");
        let metadata: Metadata = read(&metadata_path)?;
        if metadata.version != DATA_VERSION {
            return Err(DataError::Version {
                path: metadata_path.display().to_string(),
                version: metadata.version,
                supported: DATA_VERSION,
            });
        }
        let mut order = HashSet::new();
        for id in &metadata.scenario_order {
            if !order.insert(id) {
                return Err(DataError::Duplicate {
                    kind: "scenario order entry",
                    id: id.clone(),
                });
            }
        }

        let mut routes = files::<RouteDef>(&root.join("routes"), false)?;
        let mut profiles = files::<ProfileDef>(&root.join("profiles"), false)?;
        let mut scenarios = files::<ScenarioDef>(&root.join("scenarios"), false)?;
        let mut overrides = Vec::new();
        let custom = root.join("custom");
        if include_custom
            && custom
                .try_exists()
                .map_err(|error| io_error(&custom, &error))?
            && !fs::metadata(&custom)
                .map_err(|error| io_error(&custom, &error))?
                .is_dir()
        {
            return Err(DataError::Io {
                path: custom.display().to_string(),
                message: "custom data path is not a directory".to_owned(),
            });
        }
        merge(
            &mut routes,
            if include_custom {
                files(&custom.join("routes"), true)?
            } else {
                Vec::new()
            },
            "route",
            &mut overrides,
        )?;
        merge(
            &mut profiles,
            if include_custom {
                files(&custom.join("profiles"), true)?
            } else {
                Vec::new()
            },
            "profile",
            &mut overrides,
        )?;
        merge(
            &mut scenarios,
            if include_custom {
                files(&custom.join("scenarios"), true)?
            } else {
                Vec::new()
            },
            "scenario",
            &mut overrides,
        )?;

        scenarios.sort_by_key(|scenario| {
            metadata
                .scenario_order
                .iter()
                .position(|id| id == &scenario.id)
                .unwrap_or(usize::MAX)
        });
        if scenarios.is_empty() {
            return Err(DataError::Invalid {
                id: root.display().to_string(),
                problem: "the catalogue has no scenarios".to_owned(),
            });
        }
        let mut catalogue = Self::new(routes, profiles, scenarios)?;
        catalogue.overrides = overrides;
        Ok(catalogue)
    }
}

fn io_error(path: &Path, error: &std::io::Error) -> DataError {
    DataError::Io {
        path: path.display().to_string(),
        message: error.to_string(),
    }
}

fn read<T: DeserializeOwned>(path: &Path) -> Result<T, DataError> {
    let text = fs::read_to_string(path).map_err(|error| io_error(path, &error))?;
    ron::from_str(&text).map_err(|error| DataError::Parse {
        file: path.display().to_string(),
        message: error.to_string(),
    })
}

fn files<T: DeserializeOwned>(directory: &Path, optional: bool) -> Result<Vec<T>, DataError> {
    if optional
        && !directory
            .try_exists()
            .map_err(|error| io_error(directory, &error))?
    {
        return Ok(Vec::new());
    }
    let entries = fs::read_dir(directory).map_err(|error| io_error(directory, &error))?;
    let mut paths: Vec<PathBuf> = entries
        .map(|entry| {
            entry
                .map(|entry| entry.path())
                .map_err(|error| io_error(directory, &error))
        })
        .collect::<Result<_, _>>()?;
    paths.retain(|path| path.extension().is_some_and(|ext| ext == "ron"));
    paths.sort();
    paths.iter().map(|path| read(path)).collect()
}

fn merge<T: Definition>(
    base: &mut Vec<T>,
    custom: Vec<T>,
    kind: &'static str,
    overrides: &mut Vec<String>,
) -> Result<(), DataError> {
    let mut seen = HashSet::new();
    for definition in base.iter() {
        if !seen.insert(definition.id().to_owned()) {
            return Err(DataError::Duplicate {
                kind,
                id: definition.id().to_owned(),
            });
        }
    }
    seen.clear();
    for definition in custom {
        let id = definition.id().to_owned();
        if !seen.insert(id.clone()) {
            return Err(DataError::Duplicate { kind, id });
        }
        if let Some(existing) = base.iter_mut().find(|item| item.id() == id) {
            *existing = definition;
            overrides.push(format!("{kind} {id}"));
        } else {
            base.push(definition);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    use tabletop_core::{Engine, Replay};
    use tabletop_testkit::{NetPlan, network_play, walked};

    use super::{Catalogue, DataError};
    use crate::GlidePath;

    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Result<Self, Box<dyn std::error::Error>> {
            let path = std::env::temp_dir().join(format!(
                "glide-path-data-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir(&path)?;
            let fixture = Self(path);
            fixture.write("catalogue.ron", r#"(version: 1, scenario_order: ["S"])"#)?;
            fixture.write(
                "routes/base.ron",
                r#"RouteDef(id: "R", name: "Original", segments: [(), ()])"#,
            )?;
            fixture.write("profiles/base.ron", r#"ProfileDef(id: "P", name: "Profile", steps: [(altitude: 1000, first: Captain), (altitude: 0, first: FirstOfficer)])"#)?;
            fixture.write(
                "scenarios/base.ron",
                r#"ScenarioDef(id: "S", name: "Base", tier: Routine, route: "R", profile: "P")"#,
            )?;
            Ok(fixture)
        }

        fn write(&self, name: &str, text: &str) -> std::io::Result<()> {
            let path = self.0.join(name);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(path, text)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            if let Err(error) = std::fs::remove_dir_all(&self.0) {
                eprintln!("could not remove {}: {error}", self.0.display());
            }
        }
    }

    #[test]
    fn custom_files_replace_by_id_and_add_scenarios() -> Result<(), Box<dyn std::error::Error>> {
        let fixture = Fixture::new()?;
        fixture.write(
            "custom/routes/changed.ron",
            r#"RouteDef(id: "R", name: "Custom", segments: [(), ()])"#,
        )?;
        fixture.write(
            "custom/profiles/changed.ron",
            r#"ProfileDef(id: "P", name: "Custom profile", steps: [(altitude: 2000, first: Captain), (altitude: 0, first: FirstOfficer)])"#,
        )?;
        fixture.write(
            "custom/scenarios/changed.ron",
            r#"ScenarioDef(id: "S", name: "Custom scenario", tier: Challenging, route: "R", profile: "P")"#,
        )?;
        fixture.write(
            "custom/scenarios/new.ron",
            r#"ScenarioDef(id: "NEW", name: "New", tier: Expert, route: "R", profile: "P")"#,
        )?;
        let catalogue = Catalogue::load(fixture.path())?;
        assert_eq!(
            catalogue.overrides(),
            ["route R", "profile P", "scenario S"]
        );
        let changed = catalogue.scenario("S")?;
        assert_eq!(changed.name, "Custom scenario");
        assert_eq!(changed.route.name, "Custom");
        assert_eq!(changed.descent.name, "Custom profile");
        assert_eq!(catalogue.scenario("NEW")?.route.name, "Custom");
        assert_eq!(
            catalogue
                .scenarios()
                .iter()
                .map(|s| s.id.as_str())
                .collect::<Vec<_>>(),
            ["S", "NEW"]
        );
        Ok(())
    }

    #[test]
    fn errors_identify_bad_versions_files_and_duplicate_ids()
    -> Result<(), Box<dyn std::error::Error>> {
        let fixture = Fixture::new()?;
        fixture.write("catalogue.ron", "(version: 2)")?;
        assert!(matches!(
            Catalogue::load(fixture.path()),
            Err(DataError::Version { version: 2, .. })
        ));
        fixture.write("catalogue.ron", "(version: 1)")?;
        fixture.write(
            "custom/routes/a.ron",
            r#"RouteDef(id: "R", name: "A", segments: [(), ()])"#,
        )?;
        fixture.write(
            "custom/routes/b.ron",
            r#"RouteDef(id: "R", name: "B", segments: [(), ()])"#,
        )?;
        assert!(matches!(
            Catalogue::load(fixture.path()),
            Err(DataError::Duplicate { kind: "route", .. })
        ));
        fixture.write("custom/routes/b.ron", "broken")?;
        let error = Catalogue::load(fixture.path())
            .err()
            .ok_or("invalid RON was accepted")?;
        assert!(error.to_string().contains("b.ron"));
        assert_eq!(
            Catalogue::load_official(fixture.path())?
                .scenario("S")?
                .route
                .name,
            "Original"
        );
        fixture.write(
            "custom/routes/b.ron",
            r#"RouteDef(id: "OTHER", name: "B", segments: [(), ()], unknown: 1)"#,
        )?;
        assert!(matches!(
            Catalogue::load(fixture.path()),
            Err(DataError::Parse { .. })
        ));
        std::fs::remove_file(fixture.path().join("custom/routes/b.ron"))?;
        fixture.write(
            "custom/scenarios/bad.ron",
            r#"ScenarioDef(id: "BAD", name: "Bad", tier: Routine, route: "missing", profile: "P")"#,
        )?;
        assert!(matches!(
            Catalogue::load(fixture.path()),
            Err(DataError::Unknown { .. })
        ));
        assert!(matches!(
            Catalogue::load(fixture.path().join("absent")),
            Err(DataError::Io { .. })
        ));
        let other = Fixture::new()?;
        other.write("custom", "not a directory")?;
        assert!(matches!(
            Catalogue::load(other.path()),
            Err(DataError::Io { .. })
        ));
        Ok(())
    }

    #[test]
    fn saved_replay_keeps_resolved_data_after_files_change()
    -> Result<(), Box<dyn std::error::Error>> {
        let fixture = Fixture::new()?;
        let scenario = Catalogue::load(fixture.path())?.scenario("S")?;
        let (engine, _) = Engine::<GlidePath>::new(scenario, 1)?;
        let saved = ron::to_string(engine.replay())?;
        fixture.write(
            "routes/base.ron",
            r#"RouteDef(id: "R", name: "Changed", segments: [(), (), ()])"#,
        )?;
        let changed = Catalogue::load(fixture.path())?.scenario("S")?;
        assert_eq!(changed.route.segments.len(), 3);
        let replay: Replay<GlidePath> = ron::from_str(&saved)?;
        assert_eq!(replay.config().route.name, "Original");
        assert_eq!(replay.config().route.segments.len(), 2);
        replay.run()?;
        let summary = network_play::<GlidePath>(
            replay.config(),
            walked::<GlidePath>,
            &NetPlan {
                games: 1,
                ..NetPlan::default()
            },
        )?;
        assert_eq!(summary.finished, 1);
        Ok(())
    }
}
