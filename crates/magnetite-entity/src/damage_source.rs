// More ways to build damage sources, by registry name.

use crate::entity::DamageSource;
use crate::math::Vec3;

fn kind_of(name: &str) -> i32 {
    let name = if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    };
    magnetite_data::network::registry("minecraft:damage_type")
        .and_then(|r| r.id_of(&name))
        .map_or(0, |i| i as i32)
}

impl DamageSource {
    /// Damage type id with its namespace, empty when unknown.
    pub fn type_name(&self) -> &'static str {
        magnetite_data::network::registry("minecraft:damage_type")
            .and_then(|r| r.entries.get(usize::try_from(self.kind).ok()?))
            .map_or("", |e| e.id.as_str())
    }

    /// A source of a damage type without an attacker.
    pub fn named(name: &str) -> Self {
        let mut s = Self {
            kind: kind_of(name),
            attacker: None,
            source_pos: None,
            by_player: false,
            bypasses_cooldown: false,
            creative: false,
            direct: None,
        };
        s.bypasses_cooldown = s.is("minecraft:bypasses_cooldown");
        s
    }

    /// The same source caused by an entity at a position.
    pub fn caused_by(mut self, attacker: i32, pos: Vec3, by_player: bool) -> Self {
        self.attacker = Some(attacker);
        self.source_pos = Some(pos);
        self.by_player = by_player;
        self
    }
}
