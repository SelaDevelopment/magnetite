// The unique id and the plugin data a world keeps between starts.

use crate::storage::{FileWriter, read_uuid, uuid_tag};
use crate::worlds::{folder_of_key, unwrap, wrap};
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_nbt::{Compound, read_named, write_named};
use std::path::PathBuf;
use std::sync::Arc;
use uuid::Uuid;

/// The folder of the worlds with the writer of their files.
#[derive(Clone)]
pub(crate) struct WorldFiles {
    pub root: PathBuf,
    pub files: Arc<FileWriter>,
}

impl WorldFiles {
    fn path(&self, key: &str, name: &str) -> PathBuf {
        let data = self.root.join(folder_of_key(key)).join("data/paper");
        data.join(name).with_extension("dat")
    }

    fn saved(&self, key: &str, name: &str) -> Option<Compound> {
        unwrap(self.files.read(&self.path(key, name)))
    }

    /// The data plugins stored on a world.
    pub(crate) fn values(&self, key: &str) -> Option<Compound> {
        self.saved(key, "persistent_data_container")
    }

    /// The unique id of a world.
    pub(crate) fn uuid(&self, key: &str, name: &str) -> Uuid {
        // Older builds left an id they never used without the plugin data beside it.
        let known = self.values(key).and_then(|_| self.saved(key, "metadata"));
        known
            .and_then(|m| read_uuid(m.get("uuid")?))
            .or_else(|| self.older_uuid(key))
            .unwrap_or_else(|| magnetite_net::name_uuid(format!("magnetite:{name}").as_bytes()))
    }

    // Spigot and older Paper builds kept the id in uid.dat.
    fn older_uuid(&self, key: &str) -> Option<Uuid> {
        if key != crate::dimension::name(crate::dimension::OVERWORLD) {
            return None;
        }
        let bytes = std::fs::read(self.root.join("uid.dat")).ok()?;
        Some(Uuid::from_bytes(bytes.try_into().ok()?))
    }

    /// Writes the id of a world down so that it never changes.
    pub(crate) fn keep(&self, key: &str, name: &str) {
        let values = self.values(key);
        if values.is_some() && self.saved(key, "metadata").is_some() {
            return;
        }
        let mut meta = Compound::new();
        meta.insert("uuid".into(), uuid_tag(&self.uuid(key, name)));
        self.files
            .write(self.path(key, "metadata"), wrap(meta), false);
        if values.is_none() {
            self.write_values(key, Compound::new());
        }
    }

    /// Waits until the files are written.
    #[cfg(test)]
    pub(crate) fn flush(&self) {
        self.files.flush();
    }

    fn write_values(&self, key: &str, values: Compound) {
        let path = self.path(key, "persistent_data_container");
        self.files.write(path, wrap(values), false);
    }

    /// Saves the data plugins stored on a world.
    pub(crate) fn set_values(&self, key: &str, name: &str, values: Compound) {
        self.keep(key, name);
        self.write_values(key, values);
    }
}

/// What the world data host call asks for.
mod ask {
    pub const ID: i32 = 0;
    pub const VALUES: i32 = 1;
    pub const SET_VALUES: i32 = 2;
}

impl crate::host::GameHost {
    /// Handles the world data host call.
    pub(crate) fn world_data(&self, r: &mut WireReader<'_>, w: &mut WireWriter) -> Result<(), i32> {
        let files = self.world_files.get().ok_or(-1)?;
        let action = r.int().ok_or(-1)?;
        let (key, name) = if action == ask::ID {
            (r.str().ok_or(-1)?.to_owned(), r.str().ok_or(-1)?.to_owned())
        } else {
            let dim = self.world_dim(r.int().ok_or(-1)?).ok_or(-1)?;
            let list = self.world_list.read();
            let world = list.iter().find(|x| x.id == dim).ok_or(-1)?;
            (world.key.clone(), world.name.clone())
        };
        match action {
            ask::ID => {
                let id = files.uuid(&key, &name).as_u128();
                w.long((id >> 64) as i64).long(id as i64);
            }
            ask::VALUES => {
                let mut raw = Vec::new();
                write_named(&mut raw, "", &files.values(&key).unwrap_or_default());
                w.bytes(&raw);
            }
            ask::SET_VALUES => {
                let mut bytes = r.bytes().ok_or(-1)?;
                let (_, values) = read_named(&mut bytes).map_err(|_| -1)?;
                files.set_values(&key, &name, values);
            }
            _ => return Err(-1),
        }
        Ok(())
    }
}
