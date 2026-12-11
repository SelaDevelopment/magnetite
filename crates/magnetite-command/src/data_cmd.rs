use crate::data::{DataTarget, parse_target};
use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::nbtpath::NbtPath;
use crate::snbt;
use magnetite_nbt::{Compound, Tag};

type R = Result<i32, CommandError>;

fn err(key: &str) -> CommandError {
    tr(key, vec![]).into()
}

fn target(c: &Ctx, kind_at: usize) -> Result<DataTarget, CommandError> {
    let kind = c.at(kind_at).to_owned();
    parse_target(&*c.server, c.source, &c.env.dim, &kind, c.at(kind_at + 1))
}

fn single(path: &NbtPath, t: &DataTarget, c: &Ctx) -> Result<Tag, CommandError> {
    let root = Tag::Compound(t.get(&*c.server)?);
    let mut found = path.get(&root)?;
    if found.len() != 1 {
        return Err(err("commands.data.get.multiple"));
    }
    Ok(found.remove(0))
}

fn numeric(t: &Tag) -> Option<f64> {
    match t {
        Tag::Byte(v) => Some(*v as f64),
        Tag::Short(v) => Some(*v as f64),
        Tag::Int(v) => Some(*v as f64),
        Tag::Long(v) => Some(*v as f64),
        Tag::Float(v) => Some(*v as f64),
        Tag::Double(v) => Some(*v),
        _ => None,
    }
}

fn parse_nbt_value(s: &str) -> Result<Tag, CommandError> {
    snbt::parse(s).map_err(|e| tr("argument.nbt.invalid", vec![text(e)]).into())
}

pub fn data(c: &mut Ctx) -> R {
    let lits = c.lits();
    match lits.get(1).copied().unwrap_or("") {
        "merge" => {
            let t = target(c, 2)?;
            let nbt = snbt::parse_compound(c.at(4))
                .map_err(|e| CommandError::from(tr("argument.nbt.invalid", vec![text(e)])))?;
            let old = t.get(&*c.server)?;
            if snbt::too_deep(&Tag::Compound(nbt.clone()), 0) {
                return Err(err("arguments.nbtpath.too_deep"));
            }
            let mut new = old.clone();
            snbt::merge(&mut new, &nbt);
            if old == new {
                return Err(err("commands.data.merge.failed"));
            }
            t.set(c.server, &new)?;
            c.ok(t.modified(), true);
            Ok(1)
        }
        "get" => {
            let t = target(c, 2)?;
            if c.walk.steps.len() <= 4 {
                let d = t.get(&*c.server)?;
                c.ok(t.print(&Tag::Compound(d)), false);
                return Ok(1);
            }
            let path = NbtPath::parse(c.at(4))?;
            let tag = single(&path, &t, c)?;
            if c.walk.steps.len() > 5 {
                let scale: f64 = c.at(5).parse().unwrap_or(1.0);
                let Some(v) = numeric(&tag) else {
                    return Err(tr("commands.data.get.invalid", vec![text(path.text())]).into());
                };
                let r = (v * scale).floor() as i32;
                c.ok(t.print_scaled(&path, scale, r), false);
                return Ok(r);
            }
            let r = match &tag {
                Tag::Compound(m) => m.len() as i32,
                Tag::String(s) => s.encode_utf16().count() as i32,
                Tag::List(l) => l.len() as i32,
                Tag::ByteArray(a) => a.len() as i32,
                Tag::IntArray(a) => a.len() as i32,
                Tag::LongArray(a) => a.len() as i32,
                n => numeric(n).map_or(0, |v| v.floor() as i32),
            };
            c.ok(t.print(&tag), false);
            Ok(r)
        }
        "remove" => {
            let t = target(c, 2)?;
            let path = NbtPath::parse(c.at(4))?;
            let mut root = Tag::Compound(t.get(&*c.server)?);
            let n = path.remove(&mut root);
            if n == 0 {
                return Err(err("commands.data.merge.failed"));
            }
            if let Tag::Compound(m) = root {
                t.set(c.server, &m)?;
            }
            c.ok(t.modified(), true);
            Ok(n)
        }
        _ => modify(c),
    }
}

fn substring(s: &str, start: i32, end: Option<i32>) -> Result<String, CommandError> {
    let chars: Vec<char> = s.chars().collect();
    let len = chars.len() as i32;
    let abs = |i: i32| if i >= 0 { i } else { len + i };
    let a = abs(start);
    let b = end.map_or(len, abs);
    if a >= 0 && b <= len && a <= b {
        Ok(chars[a as usize..b as usize].iter().collect())
    } else {
        Err(tr(
            "commands.data.modify.invalid_substring",
            vec![text(a.to_string()), text(b.to_string())],
        )
        .into())
    }
}

fn modify(c: &mut Ctx) -> R {
    let lits = c.lits();
    if lits.contains(&"compute") {
        return Err(text("data modify compute is not supported yet").into());
    }
    let tpath = NbtPath::parse(c.at(4))?;
    let mode = c.at(5).to_owned();
    let m = if mode == "insert" { 7 } else { 6 };
    let index: i32 = if mode == "insert" {
        c.at(6).parse().unwrap_or(0)
    } else {
        0
    };
    let src_kind = c.at(m).to_owned();
    let source: Vec<Tag> = match src_kind.as_str() {
        "value" => vec![parse_nbt_value(c.at(m + 1))?],
        "from" | "string" => {
            let s = parse_target(&*c.server, c.source, &c.env.dim, c.at(m + 1), c.at(m + 2))?;
            let n = c.walk.steps.len();
            let root = Tag::Compound(s.get(&*c.server)?);
            let found = if n > m + 3 {
                NbtPath::parse(c.at(m + 3))?.get(&root)?
            } else {
                vec![root]
            };
            if src_kind == "from" {
                found
            } else {
                let start: Option<i32> = (n > m + 4).then(|| c.at(m + 4).parse().unwrap_or(0));
                let end: Option<i32> = (n > m + 5).then(|| c.at(m + 5).parse().unwrap_or(0));
                let mut out = Vec::new();
                for tag in found {
                    let s = match &tag {
                        Tag::String(s) => s.clone(),
                        Tag::List(_)
                        | Tag::Compound(_)
                        | Tag::ByteArray(_)
                        | Tag::IntArray(_)
                        | Tag::LongArray(_) => {
                            return Err(tr(
                                "commands.data.modify.expected_value",
                                vec![snbt::pretty(&tag)],
                            )
                            .into());
                        }
                        other => other.to_string(),
                    };
                    let r = match start {
                        Some(a) => substring(&s, a, end)?,
                        None => s,
                    };
                    out.push(Tag::String(r));
                }
                out
            }
        }
        _ => return Err(err("command.unknown.command")),
    };
    // Vanilla resolves the source before the target.
    let t = target(c, 2)?;
    let mut root = Tag::Compound(t.get(&*c.server)?);
    let changed = match mode.as_str() {
        "insert" => tpath.insert(index, &mut root, &source)?,
        "prepend" => tpath.insert(0, &mut root, &source)?,
        "append" => tpath.insert(-1, &mut root, &source)?,
        "set" => tpath.set(
            &mut root,
            source
                .last()
                .ok_or_else(|| err("commands.data.merge.failed"))?,
        )?,
        _ => {
            let mut combined = Compound::new();
            for s in &source {
                if snbt::too_deep(s, 0) {
                    return Err(err("arguments.nbtpath.too_deep"));
                }
                let Tag::Compound(m) = s else {
                    return Err(tr(
                        "commands.data.modify.expected_object",
                        vec![snbt::pretty(s)],
                    )
                    .into());
                };
                snbt::merge(&mut combined, m);
            }
            tpath.merge_into(&mut root, &combined)?
        }
    };
    if changed == 0 {
        return Err(err("commands.data.merge.failed"));
    }
    if let Tag::Compound(m) = root {
        t.set(c.server, &m)?;
    }
    c.ok(t.modified(), true);
    Ok(changed)
}
