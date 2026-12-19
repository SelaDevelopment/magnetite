use crate::dispatch::CommandError;
use crate::lang::{text, tr};
use crate::nbtpath::NbtPath;
use crate::selector::{Source, Target};
use crate::server::Server;
use crate::snbt;
use magnetite_nbt::{Compound, Tag};
use magnetite_text::Component;

/// Something data commands can read and write.
#[derive(Debug, Clone)]
pub enum DataTarget {
    /// A block entity.
    Block([i32; 3]),
    Entity(Target),
    /// Command storage by id.
    Storage(String),
}

impl DataTarget {
    /// Current data.
    pub fn get(&self, server: &dyn Server) -> Result<Compound, CommandError> {
        match self {
            DataTarget::Block(p) => server
                .block_entity_nbt(*p)
                .ok_or_else(|| tr("commands.data.block.invalid", vec![]).into()),
            DataTarget::Entity(t) => {
                let mut c = server.entity_nbt(t.id).ok_or_else(|| {
                    CommandError::from(tr("commands.data.entity.invalid", vec![]))
                })?;
                let tags = server.cmd().tags_of(&t.uuid);
                if !tags.is_empty() {
                    c.insert(
                        "Tags".into(),
                        Tag::List(tags.into_iter().map(Tag::String).collect()),
                    );
                }
                Ok(c)
            }
            DataTarget::Storage(id) => Ok(server.cmd().storage_get(id)),
        }
    }

    /// Replaces the data.
    pub fn set(&self, server: &mut dyn Server, c: &Compound) -> Result<(), CommandError> {
        match self {
            DataTarget::Block(p) => {
                if server.set_block_entity_nbt(*p, c) {
                    Ok(())
                } else {
                    Err(tr("commands.data.block.invalid", vec![]).into())
                }
            }
            DataTarget::Entity(t) => {
                if t.is_player() {
                    return Err(tr("commands.data.entity.invalid", vec![]).into());
                }
                let mut c = c.clone();
                if let Some(Tag::List(l)) = c.shift_remove("Tags") {
                    let set = l
                        .iter()
                        .filter_map(Tag::as_str)
                        .map(str::to_owned)
                        .collect();
                    server.cmd_mut().set_tags(t.uuid, set);
                }
                c.shift_remove("UUID");
                if server.set_entity_nbt(t.id, &c) {
                    Ok(())
                } else {
                    Err(tr("commands.data.entity.invalid", vec![]).into())
                }
            }
            DataTarget::Storage(id) => {
                server.cmd_mut().storage_set(id, c.clone());
                Ok(())
            }
        }
    }

    /// Message after the data changed.
    pub fn modified(&self, server: &dyn Server) -> Component {
        match self {
            DataTarget::Block(p) => tr(
                "commands.data.block.modified",
                vec![
                    text(p[0].to_string()),
                    text(p[1].to_string()),
                    text(p[2].to_string()),
                ],
            ),
            DataTarget::Entity(t) => {
                tr("commands.data.entity.modified", vec![server.shown_name(t)])
            }
            DataTarget::Storage(id) => tr("commands.data.storage.modified", vec![text(id.clone())]),
        }
    }

    fn prefix(&self) -> &'static str {
        match self {
            DataTarget::Block(_) => "block",
            DataTarget::Entity(_) => "entity",
            DataTarget::Storage(_) => "storage",
        }
    }

    fn args(&self, server: &dyn Server) -> Vec<Component> {
        match self {
            DataTarget::Block(p) => vec![
                text(p[0].to_string()),
                text(p[1].to_string()),
                text(p[2].to_string()),
            ],
            DataTarget::Entity(t) => vec![server.shown_name(t)],
            DataTarget::Storage(id) => vec![text(id.clone())],
        }
    }

    /// Message that prints a tag.
    pub fn print(&self, server: &dyn Server, tag: &Tag) -> Component {
        let mut a = self.args(server);
        a.push(snbt::pretty(tag));
        tr(&format!("commands.data.{}.query", self.prefix()), a)
    }

    /// Message that prints a tag found by a path with a scale.
    pub fn print_scaled(
        &self,
        server: &dyn Server,
        path: &NbtPath,
        scale: f64,
        result: i32,
    ) -> Component {
        let mut a = self.args(server);
        a.push(text(path.text()));
        a.push(text(snbt::java_float(scale, false)));
        a.push(text(result.to_string()));
        tr(&format!("commands.data.{}.get", self.prefix()), a)
    }
}

/// Reads a data target given as a kind and its argument texts.
pub fn parse_target(
    server: &dyn Server,
    src: &Source,
    dim: &str,
    kind: &str,
    arg: &str,
) -> Result<DataTarget, CommandError> {
    match kind {
        "block" => {
            // A loaded block inside the world that has a block entity.
            let p = crate::args::block_pos(arg, src.pos, src.rot)?;
            let p = crate::util::loaded_pos(server, dim, p)?;
            if server.block_entity_nbt(p).is_none() {
                return Err(tr("commands.data.block.invalid", vec![]).into());
            }
            Ok(DataTarget::Block(p))
        }
        "entity" => {
            let sel = crate::selector::Selector::parse(arg)?;
            crate::argument::entity(&sel, true, false)?;
            let t = sel
                .find(server, src, dim)?
                .into_iter()
                .next()
                .ok_or_else(|| CommandError::from(tr("argument.entity.notfound.entity", vec![])))?;
            Ok(DataTarget::Entity(t))
        }
        _ => Ok(DataTarget::Storage(crate::state::normalize(arg))),
    }
}
