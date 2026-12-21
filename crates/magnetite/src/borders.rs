// World borders of every dimension.

use crate::game::Game;
use magnetite_command::state::CommandState;
use magnetite_nbt::{Compound, Tag};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The vanilla dimensions.
const DIMS: [&str; 3] = [
    "minecraft:overworld",
    "minecraft:the_nether",
    "minecraft:the_end",
];

fn file(root: &Path, key: &str) -> PathBuf {
    root.join(crate::worlds::folder_of_key(key))
        .join("data/minecraft/world_border.dat")
}

// First data version that counts the warning time in ticks.
const TICKS: i64 = 4657;

// Turns the warning time of an older save from seconds into ticks.
fn in_ticks(mut data: Compound, version: Option<&Tag>) -> Compound {
    if version.and_then(Tag::as_i64).is_some_and(|v| v < TICKS)
        && let Some(time) = data.get("warning_time").and_then(Tag::as_i64)
    {
        let ticks = (time as i32).wrapping_mul(20);
        data.insert("warning_time".into(), Tag::Int(ticks));
    }
    data
}

fn data_of(path: &Path) -> Option<Compound> {
    let root = crate::storage::read_file(path)?;
    let data = root.get("data")?.as_compound()?.clone();
    Some(in_ticks(data, root.get("DataVersion")))
}

// The single border of an older save.
fn legacy(root: &Path, level: &Compound) -> Option<Compound> {
    if let Some(d) = data_of(&root.join("data/minecraft/world_border.dat")) {
        return Some(d);
    }
    if let Some(Tag::Compound(c)) = level.get("world_border") {
        return Some(in_ticks(c.clone(), level.get("DataVersion")));
    }
    level.get("BorderSize")?;
    let num = |k: &str, def: f64| match level.get(k) {
        Some(Tag::Double(v)) => *v,
        Some(Tag::Float(v)) => f64::from(*v),
        Some(t) => t.as_i64().map_or(def, |v| v as f64),
        None => def,
    };
    let mut c = Compound::new();
    for (to, from, def) in [
        ("center_x", "BorderCenterX", 0.0),
        ("center_z", "BorderCenterZ", 0.0),
        ("size", "BorderSize", magnetite_command::border::MAX_SIZE),
        ("lerp_target", "BorderSizeLerpTarget", 0.0),
        ("safe_zone", "BorderSafeZone", 5.0),
        ("damage_per_block", "BorderDamagePerBlock", 0.2),
    ] {
        c.insert(to.into(), Tag::Double(num(from, def)));
    }
    c.insert(
        "lerp_time".into(),
        Tag::Long(num("BorderSizeLerpTime", 0.0) as i64),
    );
    c.insert(
        "warning_blocks".into(),
        Tag::Int(num("BorderWarningBlocks", 5.0) as i32),
    );
    c.insert(
        "warning_time".into(),
        Tag::Int((num("BorderWarningTime", 15.0) as i32).wrapping_mul(20)),
    );
    Some(c)
}

// The vanilla upgrade divides the nether center by eight.
fn scaled(c: &Compound, divider: f64) -> Compound {
    let mut c = c.clone();
    for k in ["center_x", "center_z"] {
        let v = match c.get(k) {
            Some(Tag::Double(v)) => *v,
            Some(t) => t.as_i64().map_or(0.0, |v| v as f64),
            None => 0.0,
        };
        c.insert(k.into(), Tag::Double(v / divider));
    }
    c
}

/// Loads the border of every dimension.
pub(crate) fn load(root: &Path, level: &Compound, cmd: &mut CommandState) {
    let old = legacy(root, level);
    for (i, id) in DIMS.iter().enumerate() {
        let (data, migrated) = match data_of(&file(root, id)) {
            Some(d) => (d, false),
            None => match &old {
                Some(l) => (scaled(l, if i == 1 { 8.0 } else { 1.0 }), true),
                None => continue,
            },
        };
        let b = cmd.border_of_mut(id);
        b.load_nbt(&data);
        b.dirty = migrated;
    }
}

/// Loads the saved border of a world that came after startup.
pub(crate) fn load_one(root: &Path, key: &str, cmd: &mut CommandState) {
    if let Some(data) = data_of(&file(root, key)) {
        let b = cmd.border_of_mut(key);
        b.load_nbt(&data);
        b.dirty = false;
    }
}

/// Queues the border file of every dimension that has one.
pub(crate) fn save(root: &Path, files: &crate::storage::FileWriter, cmd: &CommandState) {
    let mut keys: Vec<String> = DIMS.iter().map(|d| (*d).to_owned()).collect();
    for (id, _) in cmd.borders() {
        if !keys.iter().any(|k| k == id) {
            keys.push(id.to_owned());
        }
    }
    for id in keys {
        save_one(root, files, cmd, &id);
    }
}

/// Queues the border file of one dimension.
pub(crate) fn save_one(
    root: &Path,
    files: &crate::storage::FileWriter,
    cmd: &CommandState,
    id: &str,
) {
    let tag = cmd
        .border_of(id)
        .map(|b| b.to_nbt())
        .unwrap_or_else(|| magnetite_command::border::WorldBorder::default().to_nbt());
    let mut c = Compound::new();
    c.insert("data".into(), Tag::Compound(tag));
    c.insert(
        "DataVersion".into(),
        Tag::Int(magnetite_anvil::DATA_VERSION),
    );
    files.write(file(root, id), c, false);
}

impl Game {
    /// Sends queued border packets to the players of the dimension each border belongs to.
    pub(crate) fn flush_border_packets(&mut self) {
        for (dim, bytes) in self.world.cmd.border_packets() {
            let Some(d) = crate::dimension::from_name(&dim) else {
                continue;
            };
            let bytes = Arc::new(bytes);
            for v in self.views.values().filter(|v| v.dim == d) {
                v.link.send_raw(bytes.clone());
            }
        }
    }

    /// Hurts players outside the border of their own dimension.
    pub(crate) fn border_damage(&mut self) {
        let ids: Vec<i32> = self.views.keys().copied().collect();
        for id in ids {
            let dim = crate::dimension::name(self.dim_of(id));
            let Some(b) = self.world.cmd.border_of(dim) else {
                continue;
            };
            let Some(p) = self.entities.published(id) else {
                continue;
            };
            let (x, z) = {
                let s = p.read();
                (s.x, s.z)
            };
            let walled =
                |e: &crate::game::GameEntity| e.player().is_some_and(|p| p.survival.walled);
            if let Some(d) = b.damage_at(x, z, 0.6)
                && !self.ent(id).is_some_and(walled)
            {
                let _ = crate::survival::command::run(
                    self,
                    magnetite_command::SurvivalOp::Damage {
                        target: id,
                        amount: d,
                        damage_type: "minecraft:outside_border".into(),
                        by: None,
                        cause: None,
                        at: None,
                    },
                );
            }
        }
    }
}

#[cfg(test)]
#[path = "border_wall_tests.rs"]
mod wall_tests;
