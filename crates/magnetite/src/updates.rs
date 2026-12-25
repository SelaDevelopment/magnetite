// Looks for newer builds of this server on GitHub.

use crate::Handle;
use magnetite_command::updates::{self, DOWNLOADS, Standing, Updates};
use magnetite_data::version::VERSION_NAME;
use serde::Deserialize;
use std::time::Duration;

const RELEASES: &str =
    "https://api.github.com/repos/SelaDevelopment/magnetite/releases?per_page=100";
const TIMEOUT: Duration = Duration::from_secs(20);
// Time from one answer to the next question.
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
// Time until the next try after a failed one.
const RETRY: Duration = Duration::from_secs(30 * 60);

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
}

/// Looks for newer builds in the background when the settings allow it.
pub fn look_for_updates(handle: &Handle, on: bool) {
    let Some(own) = updates::own_build() else {
        return;
    };
    if on {
        handle.runtime.spawn(watch(own));
    } else {
        updates::set(Updates::Off);
    }
}

async fn watch(own: u32) {
    let (mut told, mut failed) = (Updates::Unknown, false);
    loop {
        let wait = match newest(own).await {
            Ok(found) => {
                failed = false;
                updates::set(found.clone());
                if told != found {
                    tell(own, &found);
                    told = found;
                }
                EVERY
            }
            Err(e) => {
                // A server without internet says so only once.
                if !failed {
                    tracing::info!("Could not look for newer builds ({e:#})");
                }
                failed = true;
                RETRY
            }
        };
        tokio::time::sleep(wait).await;
    }
}

async fn newest(own: u32) -> anyhow::Result<Updates> {
    let list = magnetite_net::fetch::download(RELEASES, TIMEOUT).await?;
    let releases: Vec<Release> = serde_json::from_slice(&list)?;
    let tags = releases.iter().filter(|r| !r.draft).map(|r| &*r.tag_name);
    Ok(newest_of(tags, own, VERSION_NAME))
}

// The newest builds among the tags of the releases.
fn newest_of<'a>(tags: impl Iterator<Item = &'a str>, own: u32, version: &str) -> Updates {
    let mut build = own;
    let mut latest = (parts(version).unwrap_or_default(), None);
    for (name, number) in tags.filter_map(|t| t.split_once("-build.")) {
        let (Some(minecraft), Ok(number)) = (parts(name), number.parse::<u32>()) else {
            continue;
        };
        if name == version {
            build = build.max(number);
        } else if minecraft > latest.0 {
            latest = (minecraft, Some(name.to_owned()));
        }
    }
    Updates::Known {
        build,
        minecraft: latest.1,
    }
}

// The numbers of a Minecraft version.
fn parts(version: &str) -> Option<Vec<u32>> {
    version.split('.').map(|p| p.parse().ok()).collect()
}

fn tell(own: u32, found: &Updates) {
    match updates::status_of(Some(own), found) {
        (Standing::Behind, line) => tracing::warn!("{line} Download it at {DOWNLOADS}"),
        (_, line) => tracing::info!("{line}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(tags: &[&str], own: u32) -> Updates {
        newest_of(tags.iter().copied(), own, "26.4.1")
    }

    #[test]
    fn builds_count_only_for_their_own_minecraft_version() {
        let tags = ["26.4-build.38", "26.4.1-build.9", "26.4.1-build.35", "26.3"];
        let known = |build, minecraft: Option<&str>| Updates::Known {
            build,
            minecraft: minecraft.map(str::to_owned),
        };
        assert_eq!(of(&tags, 27), known(35, None));
        assert_eq!(of(&tags, 36), known(36, None));
        assert_eq!(of(&["26.4.1-build.x", "odd-build.90"], 3), known(3, None));
        let newer = ["26.5-build.1", "26.10-build.2", "26.4.1-build.35"];
        assert_eq!(of(&newer, 35), known(35, Some("26.10")));
    }

    #[test]
    fn a_release_list_reads() {
        let list = br#"[{"tag_name": "26.4.1-build.35", "draft": false, "body": "- One"}]"#;
        let read: Vec<Release> = serde_json::from_slice(list).unwrap();
        assert_eq!(read[0].tag_name, "26.4.1-build.35");
        assert!(!read[0].draft);
    }
}
