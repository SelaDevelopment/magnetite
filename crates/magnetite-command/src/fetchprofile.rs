use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};

type R = Result<i32, CommandError>;

pub fn fetchprofile(c: &mut Ctx) -> R {
    let found = if c.has("name") {
        let n = c.arg("name").unwrap_or("").to_owned();
        (crate::args::offline_uuid(&n).to_string(), n)
    } else if c.has("id") {
        let id = c.arg("id").unwrap_or("").to_owned();
        let name = c
            .server
            .players()
            .into_iter()
            .find(|p| p.uuid.to_string() == id)
            .map(|p| p.name)
            .unwrap_or_default();
        (id, name)
    } else {
        let t = c.targets("entity", false, true)?.remove(0);
        (t.uuid.to_string(), t.name)
    };
    let shown = if found.1.is_empty() {
        found.0.clone()
    } else {
        found.1.clone()
    };
    c.ok(
        tr("commands.fetchprofile.name.success", vec![text(shown)]),
        false,
    );
    Ok(1)
}
