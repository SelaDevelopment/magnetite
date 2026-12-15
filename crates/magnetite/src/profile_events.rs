use crate::plugin_profile::{read_properties, write_properties};
use magnetite_command::lists::Profile;
use magnetite_entity::plugin_hooks::ids;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_protocol::types::GameProfile;
use std::sync::{Arc, OnceLock};
use uuid::Uuid;

/// Fires an event and returns its answer. None when nobody listens.
pub(crate) type Ask = dyn Fn(u16, &[u8]) -> Option<Vec<u8>> + Send + Sync;

/// What plugins make of account lookups.
#[derive(Clone, Default)]
pub(crate) struct ProfileEvents {
    ask: Arc<OnceLock<Box<Ask>>>,
}

fn payload() -> WireWriter {
    let mut w = WireWriter::new();
    w.int(0);
    w
}

fn write_id(w: &mut WireWriter, id: Uuid) {
    let (hi, lo) = id.as_u64_pair();
    w.long(hi as i64).long(lo as i64);
}

fn read_id(r: &mut WireReader<'_>) -> Option<Uuid> {
    Some(Uuid::from_u64_pair(r.long()? as u64, r.long()? as u64))
}

impl ProfileEvents {
    /// Lets the events reach plugins.
    pub(crate) fn install(&self, ask: Box<Ask>) {
        let _ = self.ask.set(ask);
    }

    async fn fire(&self, id: u16, w: WireWriter) -> Option<Vec<u8>> {
        self.ask.get()?;
        let (ask, payload) = (self.ask.clone(), w.finish());
        // Plugins may take their time.
        tokio::task::spawn_blocking(move || ask.get()?(id, &payload))
            .await
            .ok()?
    }

    /// The account a plugin knows for a name.
    pub(crate) async fn before_lookup(&self, name: &str) -> Option<Profile> {
        let mut w = payload();
        w.str(name);
        let answer = self.fire(ids::BEFORE_LOOKUP, w).await?;
        let mut r = WireReader::new(&answer);
        (r.int()? != 0)
            .then(|| read_id(&mut r))
            .flatten()
            .map(|uuid| Profile {
                uuid,
                name: name.to_owned(),
            })
    }

    /// Tells plugins which account a name has.
    pub(crate) async fn looked_up(&self, profile: &Profile) {
        let mut w = payload();
        write_id(&mut w, profile.uuid);
        w.str(&profile.name);
        self.fire(ids::LOOKED_UP, w).await;
    }

    /// The whole profile when a plugin knows the textures of an account.
    pub(crate) async fn before_fill(&self, id: Uuid, name: Option<&str>) -> Option<GameProfile> {
        let mut w = payload();
        write_id(&mut w, id);
        w.str(name.unwrap_or_default());
        let answer = self.fire(ids::BEFORE_FILL, w).await?;
        let mut r = WireReader::new(&answer);
        let name = r.str()?.to_owned();
        let properties = read_properties(&mut r).ok()?;
        let known = !name.is_empty() && properties.iter().any(|p| p.name == "textures");
        known.then_some(GameProfile {
            id,
            name,
            properties,
        })
    }

    /// The profile after plugins saw its properties.
    pub(crate) async fn filled(&self, mut profile: GameProfile) -> GameProfile {
        let mut w = payload();
        write_id(&mut w, profile.id);
        w.str(&profile.name);
        write_properties(&mut w, &profile.properties);
        let answer = self.fire(ids::FILLED, w).await;
        let changed = answer.and_then(|a| read_properties(&mut WireReader::new(&a)).ok());
        if let Some(properties) = changed {
            profile.properties = properties;
        }
        profile
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::Profiles;
    use crate::profiles::tests::{FakeService, RISHON};
    use parking_lot::Mutex;

    const ALEX: Uuid = Uuid::from_u64_pair(5, 6);

    // A plugin that knows one account and adds a property to others.
    fn plugin(asked: &Mutex<Vec<u16>>, id: u16, payload: &[u8]) -> Option<Vec<u8>> {
        asked.lock().push(id);
        let mut r = WireReader::new(payload);
        assert_eq!(r.int(), Some(0), "the world comes first");
        let mut w = WireWriter::new();
        match id {
            ids::BEFORE_LOOKUP if r.str()? == "Alex" => {
                w.int(1).long(5).long(6);
            }
            ids::BEFORE_LOOKUP => {
                w.int(0);
            }
            ids::BEFORE_FILL if read_id(&mut r)? == ALEX => {
                w.str("Alex").int(1).str("textures").str("skin").int(0);
            }
            ids::BEFORE_FILL => {
                w.str("").int(0);
            }
            ids::FILLED => {
                w.int(1).str("cape").str("red").int(0);
            }
            _ => return None,
        }
        Some(w.finish())
    }

    #[test]
    fn plugins_answer_and_change_lookups() {
        let dir = std::env::temp_dir().join(format!("magnetite-lookups-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("a runtime");
        let service = FakeService::start(false);
        let profiles = Profiles::open(&dir, true, false, runtime.handle().clone());
        profiles.use_repository(service.repository());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let seen = asked.clone();
        profiles
            .events
            .install(Box::new(move |id, payload| plugin(&seen, id, payload)));

        let alex = profiles.resolve_blocking("Alex").expect("a plugin account");
        assert_eq!(alex.uuid, ALEX);
        let skin = profiles.fetch_blocking(ALEX).expect("a plugin profile");
        assert_eq!(skin.properties[0].value, "skin");
        assert!(service.paths().is_empty(), "no service was asked");
        assert_eq!(*asked.lock(), [ids::BEFORE_LOOKUP, ids::BEFORE_FILL]);

        asked.lock().clear();
        let found = profiles.resolve_blocking("itsrishon").expect("an account");
        assert_eq!(found.uuid.to_string(), RISHON);
        let full = profiles.fetch_blocking(found.uuid).expect("a profile");
        assert_eq!(full.properties.len(), 1);
        assert_eq!(full.properties[0].name, "cape");
        let every = [
            ids::BEFORE_LOOKUP,
            ids::LOOKED_UP,
            ids::BEFORE_FILL,
            ids::FILLED,
        ];
        assert_eq!(*asked.lock(), every);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
