// What is known about newer builds of this server.

use magnetite_data::version::VERSION_NAME;
use std::sync::{PoisonError, RwLock};

/// The page that offers every build.
pub const DOWNLOADS: &str = "https://magnetite.rishon.systems/download/";

/// The answer of the last look for newer builds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Updates {
    /// No answer came yet.
    #[default]
    Unknown,
    /// The settings turn the look off.
    Off,
    /// The newest published builds.
    Known {
        /// Newest build for the Minecraft version of this server.
        build: u32,
        /// Newest Minecraft version with a build when this server speaks an older one.
        minecraft: Option<String>,
        /// Build that already took the place of this one and waits for a restart.
        installed: Option<u32>,
    },
}

/// How this server stands against the published builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// Not a published build.
    Development,
    /// Nothing is known about newer builds.
    Unknown,
    /// No newer build exists.
    Newest,
    /// A newer build is out.
    Behind,
}

static UPDATES: RwLock<Updates> = RwLock::new(Updates::Unknown);

/// Keeps the answer of the last look for newer builds.
pub fn set(updates: Updates) {
    *UPDATES.write().unwrap_or_else(PoisonError::into_inner) = updates;
}

/// The number of this build when it was published.
pub fn own_build() -> Option<u32> {
    option_env!("MAGNETITE_BUILD")?.parse().ok()
}

/// How this server stands and the line that says so.
pub fn status() -> (Standing, String) {
    let updates = UPDATES.read().unwrap_or_else(PoisonError::into_inner);
    status_of(own_build(), &updates)
}

/// How a build stands against the published ones and the line that says so.
pub fn status_of(own: Option<u32>, updates: &Updates) -> (Standing, String) {
    let Some(own) = own else {
        let line = "You are running a development version.";
        return (Standing::Development, line.into());
    };
    let (build, minecraft, installed) = match updates {
        Updates::Known {
            build,
            minecraft,
            installed,
        } => (*build, minecraft, *installed),
        Updates::Off => {
            let line = format!("You are running build {own}. Looking for newer builds is off.");
            return (Standing::Unknown, line);
        }
        Updates::Unknown => {
            let line = format!("You are running build {own}. The newest build is not known yet.");
            return (Standing::Unknown, line);
        }
    };
    let ready = installed.is_some_and(|n| n >= build);
    let behind = build.saturating_sub(own);
    let mut line = match behind {
        _ if ready => format!(
            "Build {build} is installed and runs after the next restart. This is build {own}."
        ),
        0 => format!("You are running build {own}, the newest one for Minecraft {VERSION_NAME}."),
        1 => format!("You are 1 build behind. Build {build} is out and this is build {own}."),
        n => format!("You are {n} builds behind. Build {build} is out and this is build {own}."),
    };
    if let Some(newer) = minecraft {
        line += &format!(" Magnetite for Minecraft {newer} is out too.");
    }
    let standing = if (behind > 0 && !ready) || minecraft.is_some() {
        Standing::Behind
    } else {
        Standing::Newest
    };
    (standing, line)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(build: u32, minecraft: Option<&str>) -> Updates {
        Updates::Known {
            build,
            minecraft: minecraft.map(str::to_owned),
            installed: None,
        }
    }

    #[test]
    fn the_line_counts_the_builds_in_between() {
        let of = |own, updates: &Updates| status_of(Some(own), updates);
        let (standing, line) = of(27, &known(35, None));
        assert_eq!(standing, Standing::Behind);
        assert!(line.starts_with("You are 8 builds behind."), "{line}");
        let (_, line) = of(34, &known(35, None));
        assert!(line.starts_with("You are 1 build behind."), "{line}");
        let (standing, line) = of(35, &known(35, None));
        assert_eq!(standing, Standing::Newest);
        assert!(line.contains("the newest one"), "{line}");
        // A build that is out before its release shows counts as the newest.
        assert_eq!(of(36, &known(35, None)).0, Standing::Newest);
        let (standing, line) = of(35, &known(35, Some("99.1")));
        assert_eq!(standing, Standing::Behind);
        assert!(line.ends_with("Minecraft 99.1 is out too."), "{line}");
        let ready = Updates::Known {
            build: 35,
            minecraft: None,
            installed: Some(35),
        };
        let (standing, line) = of(27, &ready);
        assert_eq!(standing, Standing::Newest);
        assert!(line.starts_with("Build 35 is installed"), "{line}");
    }

    #[test]
    fn nothing_is_claimed_without_an_answer() {
        for updates in [Updates::Unknown, Updates::Off] {
            let (standing, line) = status_of(Some(35), &updates);
            assert_eq!(standing, Standing::Unknown);
            assert!(line.starts_with("You are running build 35."), "{line}");
        }
        let (standing, _) = status_of(None, &known(35, None));
        assert_eq!(standing, Standing::Development);
    }
}
