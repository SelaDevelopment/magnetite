// Adds the settings of newer builds to an older magnetite.toml.

use magnetite_anvil::files;
use std::io::Write;
use std::path::Path;

/// One table of the usual file.
#[derive(Default)]
struct Section<'a> {
    /// Empty for the settings above the first table.
    name: &'a str,
    /// The whole table with the comment above it.
    text: String,
    /// Every key and its line with the comment above it.
    keys: Vec<(&'a str, String)>,
}

// The table a line starts.
fn table(line: &str) -> Option<&str> {
    let line = line.split('#').next()?.trim();
    let name = line.strip_prefix('[')?.strip_suffix(']')?.trim();
    Some(name.trim_matches(['"', '\'']))
}

fn is_comment(line: &str) -> bool {
    let line = line.trim();
    line.is_empty() || line.starts_with('#')
}

// Splits the usual file into its tables.
fn sections(usual: &str) -> Vec<Section<'_>> {
    let mut done = Vec::new();
    let mut now = Section::default();
    let mut lead = String::new();
    for line in usual.lines() {
        // The comment right above a line belongs to it.
        let own = lead.rfind("\n\n").map_or(0, |i| i + 1);
        if let Some(name) = table(line) {
            let above = lead.split_off(own);
            now.text.push_str(&lead);
            done.push(std::mem::take(&mut now));
            now.name = name;
            now.text = format!("{above}{line}\n");
            lead.clear();
        } else if !is_comment(line)
            && let Some((key, _)) = line.split_once('=')
        {
            now.keys
                .push((key.trim(), format!("{}{line}\n", &lead[own..])));
            now.text.push_str(&lead);
            now.text.push_str(line);
            now.text.push('\n');
            lead.clear();
        } else {
            lead.push_str(line);
            lead.push('\n');
        }
    }
    now.text.push_str(&lead);
    done.push(now);
    done
}

// The line after the last setting of a table.
fn end_of(lines: &[String], name: &str) -> Option<usize> {
    let mut inside = name.is_empty();
    let mut end = inside.then_some(0);
    for (i, line) in lines.iter().enumerate() {
        if let Some(found) = table(line) {
            inside = found == name;
        }
        if inside && !is_comment(line) {
            end = Some(i + 1);
        }
    }
    end
}

/// The text with every setting it misses and the names of those.
fn filled(text: &str, usual: &str) -> Option<(String, Vec<String>)> {
    let mut want: toml::Table = toml::from_str(text).ok()?;
    let defaults: toml::Table = toml::from_str(usual).ok()?;
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_owned).collect();
    if let Some(last) = lines.last_mut().filter(|l| !l.ends_with('\n')) {
        last.push_str(eol);
    }
    let own = |block: &str| -> Vec<String> { block.lines().map(|l| format!("{l}{eol}")).collect() };
    let mut added = Vec::new();
    for section in sections(usual) {
        let top = section.name.is_empty();
        if !top && !want.contains_key(section.name) {
            let block = format!("\n{}", section.text.trim());
            lines.extend(own(&block));
            want.insert(section.name.into(), defaults.get(section.name)?.clone());
            added.extend(
                section
                    .keys
                    .iter()
                    .map(|(key, _)| format!("{}.{key}", section.name)),
            );
            continue;
        }
        let (have, from) = if top {
            (Some(&mut want), Some(&defaults))
        } else {
            (
                want.get_mut(section.name).and_then(|t| t.as_table_mut()),
                defaults.get(section.name).and_then(|t| t.as_table()),
            )
        };
        // A table written on one line has no place for more lines.
        let (Some(have), Some(from), Some(at)) = (have, from, end_of(&lines, section.name)) else {
            continue;
        };
        let mut block = String::new();
        for (key, text) in &section.keys {
            if !have.contains_key(*key) {
                block.push_str(text);
                have.insert((*key).into(), from.get(*key)?.clone());
                added.push(if top {
                    (*key).to_owned()
                } else {
                    format!("{}.{key}", section.name)
                });
            }
        }
        if at == 0 && !block.is_empty() {
            block = format!("{}\n\n", block.trim());
        }
        lines.splice(at..at, own(&block));
    }
    let text = lines.concat();
    // A file that would read differently stays as it is.
    let same = toml::from_str::<toml::Table>(&text).is_ok_and(|t| t == want);
    (same && !added.is_empty()).then_some((text, added))
}

// Replaces a file and keeps who may read it.
fn replace(path: &Path, text: &str) -> std::io::Result<()> {
    let path = std::fs::canonicalize(path)?;
    let rights = std::fs::metadata(&path)?.permissions();
    if rights.readonly() {
        return Err(std::io::Error::other("the file is read-only"));
    }
    let new = files::beside(&path, "_new");
    let written = std::fs::File::create(&new).and_then(|mut file| {
        std::fs::set_permissions(&new, rights)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()
    });
    let done = written.and_then(|()| {
        // A file that is mounted on its own can not be replaced.
        std::fs::rename(&new, &path).or_else(|_| std::fs::write(&path, text))
    });
    let _ = std::fs::remove_file(&new);
    done
}

/// Adds the settings a file misses with their usual values.
pub(crate) fn add(path: &Path, text: &str, usual: &str) {
    let Some((text, added)) = filled(text, usual) else {
        return;
    };
    let name = path.display();
    match replace(path, &text) {
        Ok(()) => tracing::info!("Added new settings to {name}: {}", added.join(", ")),
        Err(e) => tracing::warn!("Could not add new settings to {name}: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const USUAL: &str = "# Title.\n\n# First\na = 1\nb = \"x\"\n\n# Second\n# line\nc = true\n\n# One\n[one]\n# Deep\nd = 1\ne = 2\n# off = 3\n\n# Two\n[two]\nf = [\"g\"]\n";

    fn fill(text: &str) -> (String, Vec<String>) {
        filled(text, USUAL).expect("something is missing")
    }

    #[test]
    fn a_complete_file_stays_as_it_is() {
        assert!(filled(USUAL, USUAL).is_none());
        assert!(filled(&USUAL.replace('\n', "\r\n"), USUAL).is_none());
        assert!(filled("not a setting", USUAL).is_none());
    }

    #[test]
    fn an_empty_file_gets_everything() {
        let (text, added) = fill("");
        assert_eq!(added, ["a", "b", "c", "one.d", "one.e", "two.f"]);
        let read = |t: &str| toml::from_str::<toml::Table>(t).unwrap();
        assert_eq!(read(&text), read(USUAL));
        assert!(filled(&text, USUAL).is_none());
    }

    #[test]
    fn missing_settings_join_their_table_and_own_lines_stay() {
        let mine = "# mine\na = 5 # five\nz = 1\n\n# my table\n[one] # here\nd = 9\n\n# last\n";
        let (text, added) = fill(mine);
        assert_eq!(added, ["b", "c", "one.e", "two.f"]);
        assert_eq!(
            text,
            "# mine\na = 5 # five\nz = 1\nb = \"x\"\n\n# Second\n# line\nc = true\n\n# my table\n[one] # here\nd = 9\ne = 2\n\n# last\n\n# Two\n[two]\nf = [\"g\"]\n"
        );
    }

    #[test]
    fn a_file_keeps_its_line_ends() {
        let (text, _) = fill("a = 5\r\n[two]\r\nf = []");
        assert_eq!(text.matches('\n').count(), text.matches("\r\n").count());
        assert!(text.contains("f = []\r\n\r\n# One\r\n[one]\r\n"));
        assert!(!fill("a = 5\n").0.contains('\r'));
    }

    #[test]
    fn settings_above_the_first_table_stay_above_it() {
        let (text, added) = fill("[one]\nd = 1\ne = 2\n");
        assert_eq!(added, ["a", "b", "c", "two.f"]);
        assert!(text.starts_with("# First\na = 1\n"));
        assert!(text.contains("c = true\n\n[one]\n"));
    }

    #[test]
    fn other_ways_to_write_a_table_still_read_the_same() {
        for mine in [
            "one = { d = 4 }\n",
            "one.d = 4\n",
            "a = [\n  [1],\n  [2]\n]\n[one]\nd = 4\n",
            "[ \"one\" ]\nd = 4\n",
            "a = '''\n[one]\n'''\n",
        ] {
            let before: toml::Table = toml::from_str(mine).unwrap();
            let Some((text, _)) = filled(mine, USUAL) else {
                continue;
            };
            let after: toml::Table = toml::from_str(&text).unwrap();
            for (key, value) in &before {
                match value.as_table() {
                    Some(t) => assert!(t.iter().all(|(k, v)| after[key].get(k) == Some(v))),
                    None => assert_eq!(&after[key], value, "{mine}"),
                }
            }
        }
    }

    #[test]
    fn the_file_on_disk_gets_the_settings_once() {
        let dir = std::env::temp_dir().join(format!("magnetite-missing-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("own.toml");
        std::fs::write(&path, "a = 5\n").unwrap();
        let read = || std::fs::read_to_string(&path).unwrap();
        add(&path, &read(), USUAL);
        let first = read();
        assert!(first.starts_with("a = 5\n") && first.contains("[two]"));
        add(&path, &first, USUAL);
        assert_eq!(read(), first);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }
}
