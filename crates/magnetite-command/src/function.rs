use crate::datapack::{Pack, load_packs};
use crate::lang::{text, tr};
use crate::walk::{Walk, walk};
use magnetite_nbt::{Compound, Tag};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

/// Text with macro variables.
#[derive(Debug, Clone)]
pub struct Template {
    segments: Vec<String>,
    variables: Vec<String>,
}

fn valid_var(v: &str) -> bool {
    v.chars().all(|c| c.is_alphanumeric() || c == '_')
}

impl Template {
    /// Parses a macro line, errors when it has no variables or a bad one.
    pub fn parse(input: &str) -> Result<Template, String> {
        let mut segments = Vec::new();
        let mut variables = Vec::new();
        let mut start = 0;
        let mut index = input.find('$');
        while let Some(i) = index {
            if input[i + 1..].starts_with('(') {
                segments.push(input[start..i].to_owned());
                let end = input[i + 1..]
                    .find(')')
                    .map(|e| e + i + 1)
                    .ok_or("Unterminated macro variable")?;
                let var = &input[i + 2..end];
                if !valid_var(var) {
                    return Err(format!("Invalid macro variable name '{var}'"));
                }
                variables.push(var.to_owned());
                start = end + 1;
                index = input[start..].find('$').map(|p| p + start);
            } else {
                index = input[i + 1..].find('$').map(|p| p + i + 1);
            }
        }
        if start == 0 {
            return Err("No variables in macro".into());
        }
        if start != input.len() {
            segments.push(input[start..].to_owned());
        }
        Ok(Template {
            segments,
            variables,
        })
    }

    /// Variable names in order of use.
    pub fn variables(&self) -> &[String] {
        &self.variables
    }

    /// Fills the variables with values given in the same order.
    pub fn substitute(&self, values: &[String]) -> String {
        let mut out = String::new();
        for (i, v) in values.iter().enumerate() {
            out.push_str(&self.segments[i]);
            out.push_str(v);
        }
        if self.segments.len() > self.variables.len() {
            out.push_str(&self.segments[self.segments.len() - 1]);
        }
        out
    }
}

/// One line of a function.
#[derive(Debug, Clone)]
pub enum FnLine {
    /// A command checked at load time.
    Plain(String, Arc<Walk>),
    /// A command with macro variables.
    Macro(Template),
}

/// A data pack function.
#[derive(Debug, Clone)]
pub struct Function {
    /// Id such as example:a/b.
    pub id: String,
    /// Lines in order.
    pub lines: Vec<FnLine>,
}

impl Function {
    /// Whether any line has macro variables.
    pub fn is_macro(&self) -> bool {
        self.lines.iter().any(|l| matches!(l, FnLine::Macro(_)))
    }

    /// Variable names of all macro lines without duplicates.
    pub fn parameters(&self) -> Vec<String> {
        let mut v: Vec<String> = Vec::new();
        for l in &self.lines {
            if let FnLine::Macro(t) = l {
                for x in t.variables() {
                    if !v.contains(x) {
                        v.push(x.clone());
                    }
                }
            }
        }
        v
    }

    /// Commands ready to run, with macros filled from the arguments.
    pub fn instantiate(
        &self,
        args: Option<&Compound>,
    ) -> Result<Vec<(String, Arc<Walk>)>, crate::dispatch::CommandError> {
        let mut out = Vec::with_capacity(self.lines.len());
        let params = self.parameters();
        let values: Vec<String> = if self.is_macro() {
            let args = args.ok_or_else(|| {
                crate::dispatch::CommandError::from(tr(
                    "commands.function.error.missing_arguments",
                    vec![text(&self.id)],
                ))
            })?;
            let mut vals = Vec::new();
            for p in &params {
                let t = args.get(p).ok_or_else(|| {
                    crate::dispatch::CommandError::from(tr(
                        "commands.function.error.missing_argument",
                        vec![text(&self.id), text(p)],
                    ))
                })?;
                vals.push(stringify(t));
            }
            vals
        } else {
            Vec::new()
        };
        for l in &self.lines {
            match l {
                FnLine::Plain(t, w) => out.push((t.clone(), w.clone())),
                FnLine::Macro(t) => {
                    let picked: Vec<String> = t
                        .variables()
                        .iter()
                        .map(|v| {
                            let i = params.iter().position(|p| p == v).unwrap_or(0);
                            values[i].clone()
                        })
                        .collect();
                    let cmd = t.substitute(&picked);
                    match compile(&cmd) {
                        Ok(w) => out.push((cmd, Arc::new(w))),
                        Err(e) => {
                            return Err(tr(
                                "commands.function.error.parse",
                                vec![text(&self.id), text(cmd), text(e)],
                            )
                            .into());
                        }
                    }
                }
            }
        }
        Ok(out)
    }
}

// Formats a number the way the macro substitution does.
fn number(v: f64) -> String {
    let s = format!("{v:.15}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-" {
        "0".into()
    } else {
        s.to_owned()
    }
}

fn stringify(t: &Tag) -> String {
    match t {
        Tag::Float(v) => number(*v as f64),
        Tag::Double(v) => number(*v),
        Tag::Byte(v) => v.to_string(),
        Tag::Short(v) => v.to_string(),
        Tag::Int(v) => v.to_string(),
        Tag::Long(v) => v.to_string(),
        Tag::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Permission level functions compile with, the function-permission-level key.
static FUNCTION_LEVEL: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(2);

/// Sets the permission level functions compile with, from zero to four.
pub fn set_function_permission_level(level: u8) {
    FUNCTION_LEVEL.store(level.min(4), std::sync::atomic::Ordering::Relaxed);
}

// Walks a command against the tree of the function permission level, as when a function loads.
fn compile(cmd: &str) -> Result<Walk, String> {
    let level = FUNCTION_LEVEL.load(std::sync::atomic::Ordering::Relaxed);
    let tree = crate::dispatch::level_tree(level);
    let w = walk(tree, cmd);
    if w.consumed && w.executable {
        Ok(w)
    } else if w.steps.is_empty() || w.consumed {
        Err("Unknown or incomplete command".into())
    } else {
        Err(format!(
            "Incorrect argument for command at position {}",
            w.end
        ))
    }
}

/// Parses function file lines, errors name the line.
pub fn parse_function(id: &str, source: &str) -> Result<Function, String> {
    let lines: Vec<&str> = source.lines().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let number = i + 1;
        let mut line = lines[i].trim().to_owned();
        if line.ends_with('\\') {
            loop {
                i += 1;
                if i == lines.len() {
                    return Err("Line continuation at end of file".into());
                }
                line.pop();
                line.push_str(lines[i].trim());
                if !line.ends_with('\\') {
                    break;
                }
            }
        }
        i += 1;
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix('/') {
            if rest.starts_with('/') {
                return Err(format!(
                    "Unknown or invalid command '{line}' on line {number} (if you intended to make a comment, use '#' not '//')"
                ));
            }
            let name = rest.split([' ', '\t']).next().unwrap_or("");
            return Err(format!(
                "Unknown or invalid command '{line}' on line {number} (did you mean '{name}'? Do not use a preceding forwards slash.)"
            ));
        }
        if let Some(rest) = line.strip_prefix('$') {
            let t = Template::parse(rest)
                .map_err(|e| format!("Can't parse function line {number}: '{rest}' {e}"))?;
            out.push(FnLine::Macro(t));
        } else {
            let w = compile(&line)
                .map_err(|e| format!("Whilst parsing command on line {number}: {e}"))?;
            out.push(FnLine::Plain(line, Arc::new(w)));
        }
    }
    Ok(Function {
        id: id.to_owned(),
        lines: out,
    })
}

/// A data pack tag of functions.
#[derive(Debug, Clone, Default)]
pub struct FnTag {
    /// Entries, ids or other tags with a hash sign.
    pub values: Vec<String>,
}

/// Functions, tags and JSON data of the loaded data packs.
#[derive(Debug, Clone, Default)]
pub struct FunctionLibrary {
    /// Functions by id.
    pub functions: BTreeMap<String, Arc<Function>>,
    /// Function tags by id.
    pub tags: BTreeMap<String, FnTag>,
    /// JSON data such as predicates by kind and id.
    pub json: BTreeMap<String, BTreeMap<String, serde_json::Value>>,
    /// Packs read, in order.
    pub packs: Vec<(String, String)>,
    /// Load problems.
    pub errors: Vec<String>,
    /// Every pack found in the datapacks folder, enabled or not.
    pub available: Vec<(String, String)>,
    /// Tag files other than function tags by registry and tag id, in pack order.
    pub pack_tags: BTreeMap<String, BTreeMap<String, Vec<serde_json::Value>>>,
    /// Ids of other pack files by registry path, such as worldgen/structure or structure.
    pub ids: BTreeMap<String, std::collections::BTreeSet<String>>,
}

fn split_path(p: &str) -> Option<(&str, &str)> {
    p.split_once('/')
}

// Registry path and entry name of a pack file, worldgen registries take two path parts.
fn registry_file(rest: &str) -> Option<(&str, &str)> {
    let cut = if rest.starts_with("worldgen/") {
        rest.match_indices('/').nth(1)?.0
    } else {
        rest.find('/')?
    };
    let name = &rest[cut + 1..];
    let name = name
        .strip_suffix(".json")
        .or_else(|| name.strip_suffix(".nbt"))?;
    Some((&rest[..cut], name))
}

impl FunctionLibrary {
    /// Loads the data packs of a world directory.
    pub fn load(world: &Path) -> FunctionLibrary {
        Self::load_with(world, None)
    }

    /// Loads the enabled data packs in the given order, none enables every pack.
    pub fn load_with(world: &Path, enabled: Option<&[String]>) -> FunctionLibrary {
        crate::snbt::share_parser();
        let all = load_packs(&world.join("datapacks"));
        let available: Vec<(String, String)> = all
            .iter()
            .map(|p| (p.id.clone(), p.description.clone()))
            .collect();
        let packs: Vec<Pack> = match enabled {
            None => all,
            Some(list) => list
                .iter()
                .filter_map(|id| all.iter().find(|p| &p.id == id).cloned())
                .collect(),
        };
        let mut lib = Self::from_packs(&packs);
        lib.available = available;
        lib
    }

    /// Builds the library from packs, later packs win.
    pub fn from_packs(packs: &[Pack]) -> FunctionLibrary {
        let mut lib = FunctionLibrary::default();
        lib.packs
            .push(("vanilla".into(), "The default data for Minecraft".into()));
        for pack in packs {
            lib.packs.push((pack.id.clone(), pack.description.clone()));
        }
        for pack in packs {
            for (path, bytes) in &pack.files {
                let Some((ns, rest)) = split_path(path) else {
                    continue;
                };
                if let Some(name) = rest
                    .strip_prefix("function/")
                    .and_then(|n| n.strip_suffix(".mcfunction"))
                {
                    let id = format!("{ns}:{name}");
                    match parse_function(&id, &String::from_utf8_lossy(bytes)) {
                        Ok(f) => {
                            lib.functions.insert(id, Arc::new(f));
                        }
                        Err(e) => {
                            lib.functions.remove(&id);
                            lib.errors
                                .push(format!("Failed to load function {id}: {e}"));
                        }
                    }
                } else if let Some(name) = rest
                    .strip_prefix("tags/function/")
                    .and_then(|n| n.strip_suffix(".json"))
                {
                    let id = format!("{ns}:{name}");
                    let Ok(v) = serde_json::from_slice::<serde_json::Value>(bytes) else {
                        lib.errors
                            .push(format!("Failed to parse function tag {id}"));
                        continue;
                    };
                    let tag = lib.tags.entry(id).or_default();
                    if v.get("replace").and_then(|r| r.as_bool()).unwrap_or(false) {
                        tag.values.clear();
                    }
                    for e in v
                        .get("values")
                        .and_then(|x| x.as_array())
                        .into_iter()
                        .flatten()
                    {
                        let s = match e {
                            serde_json::Value::String(s) => Some(s.clone()),
                            serde_json::Value::Object(o) => {
                                o.get("id").and_then(|i| i.as_str()).map(str::to_owned)
                            }
                            _ => None,
                        };
                        if let Some(s) = s {
                            tag.values.push(s);
                        }
                    }
                } else if let Some(tag) = rest
                    .strip_prefix("tags/")
                    .and_then(|n| n.strip_suffix(".json"))
                {
                    // Worldgen registries have two path parts, the rest is the tag name.
                    let cut = if tag.starts_with("worldgen/") {
                        tag.match_indices('/').nth(1).map(|(i, _)| i)
                    } else {
                        tag.find('/')
                    };
                    let Some(cut) = cut else {
                        continue;
                    };
                    let Ok(v) = serde_json::from_slice::<serde_json::Value>(bytes) else {
                        lib.errors
                            .push(format!("Failed to parse tag {ns}:{}", &tag[cut + 1..]));
                        continue;
                    };
                    lib.pack_tags
                        .entry(tag[..cut].to_owned())
                        .or_default()
                        .entry(format!("{ns}:{}", &tag[cut + 1..]))
                        .or_default()
                        .push(v);
                } else if let Some((kind, name)) = rest.split_once('/')
                    && matches!(
                        kind,
                        "predicate"
                            | "advancement"
                            | "loot_table"
                            | "item_modifier"
                            | "recipe"
                            | "slot_source"
                    )
                    && let (Some(name), Ok(v)) =
                        (name.strip_suffix(".json"), serde_json::from_slice(bytes))
                {
                    lib.json
                        .entry(kind.to_owned())
                        .or_default()
                        .insert(format!("{ns}:{name}"), v);
                } else if let Some((kind, name)) = registry_file(rest) {
                    lib.ids
                        .entry(kind.to_owned())
                        .or_default()
                        .insert(format!("{ns}:{name}"));
                }
            }
        }
        lib
    }

    /// Function by id.
    pub fn function(&self, id: &str) -> Option<Arc<Function>> {
        self.functions.get(&crate::state::normalize(id)).cloned()
    }

    /// Functions of a tag with nested tags resolved, missing functions skipped.
    pub fn tag_functions(&self, id: &str) -> Vec<Arc<Function>> {
        let mut out = Vec::new();
        let mut seen = Vec::new();
        self.collect_tag(&crate::state::normalize(id), &mut out, &mut seen);
        out
    }

    fn collect_tag(&self, id: &str, out: &mut Vec<Arc<Function>>, seen: &mut Vec<String>) {
        if seen.iter().any(|s| s == id) {
            return;
        }
        seen.push(id.to_owned());
        let Some(tag) = self.tags.get(id) else {
            return;
        };
        for v in &tag.values {
            if let Some(t) = v.strip_prefix('#') {
                self.collect_tag(&crate::state::normalize(t), out, seen);
            } else if let Some(f) = self.function(v)
                && !out.iter().any(|x| x.id == f.id)
            {
                out.push(f);
            }
        }
    }

    /// JSON data such as a predicate by kind and id.
    pub fn json(&self, kind: &str, id: &str) -> Option<&serde_json::Value> {
        self.json.get(kind)?.get(&crate::state::normalize(id))
    }

    /// Ids of all functions.
    pub fn function_names(&self) -> Vec<String> {
        self.functions.keys().cloned().collect()
    }

    /// Ids of all function tags.
    pub fn tag_names(&self) -> Vec<String> {
        self.tags.keys().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_comments_continuations_and_macros() {
        let f = parse_function(
            "t:a",
            "# hi\n\nsay one\nsay a \\\n  b\n$say $(x) and $(y)\n",
        )
        .unwrap();
        assert_eq!(f.lines.len(), 3);
        assert!(f.is_macro());
        assert_eq!(f.parameters(), vec!["x", "y"]);
        let mut args = Compound::new();
        args.insert("x".into(), Tag::Int(3));
        args.insert("y".into(), Tag::String("z".into()));
        let lines = f.instantiate(Some(&args)).unwrap();
        assert_eq!(lines[1].0, "say a b");
        assert_eq!(lines[2].0, "say 3 and z");
        assert!(f.instantiate(None).is_err());
    }

    #[test]
    fn rejects_bad_lines() {
        assert!(parse_function("t:a", "nonsense here").is_err());
        assert!(parse_function("t:a", "/say hi").is_err());
        assert!(parse_function("t:a", "say hi\n// c").is_err());
    }

    #[test]
    fn tags_resolve_nested() {
        let mut lib = FunctionLibrary::default();
        let f = Arc::new(parse_function("a:x", "say hi").unwrap());
        lib.functions.insert("a:x".into(), f);
        lib.tags.insert(
            "a:inner".into(),
            FnTag {
                values: vec!["a:x".into()],
            },
        );
        lib.tags.insert(
            "a:outer".into(),
            FnTag {
                values: vec!["#a:inner".into(), "a:missing".into()],
            },
        );
        assert_eq!(lib.tag_functions("a:outer").len(), 1);
    }

    #[test]
    fn numbers_stringify() {
        assert_eq!(number(2.0), "2");
        assert_eq!(number(1.5), "1.5");
        assert_eq!(number(-0.25), "-0.25");
    }
}
