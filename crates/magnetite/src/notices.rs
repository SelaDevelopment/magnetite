// The join and quit messages Rust and Java plugins change together.

use crate::game::Game;
use crate::host::GameHost;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_text::{Component, NamedColor};

/// The message of a joining or leaving player on its way through Java.
pub struct Notice {
    // What Rust plugins made of the message. None when they left it alone.
    given: Option<Option<String>>,
    // True when Rust listeners want to hear what Java made of it.
    back: bool,
    // What Java made of it.
    said: Option<Option<String>>,
}

const GET: i32 = 0;
const TELL: i32 = 1;

const USUAL: i32 = 0;
const HIDDEN: i32 = 1;
const TEXT: i32 = 2;

/// A yellow line about a player.
pub(crate) fn usual(text: String) -> Component {
    Component::text(text).color(NamedColor::Yellow)
}

impl GameHost {
    /// Gives Java the message to begin with and takes the one its plugins leave.
    pub(crate) fn plugin_notice(
        &self,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let (sub, id) = (r.int().ok_or(-1)?, r.int().ok_or(-1)?);
        let mut all = self.notices.lock();
        let notice = all.get_mut(&id);
        match sub {
            GET => {
                match notice.as_ref().and_then(|n| n.given.as_ref()) {
                    None => w.int(USUAL),
                    Some(None) => w.int(HIDDEN),
                    Some(Some(json)) => w.int(TEXT).str(json),
                };
                w.int(i32::from(notice.is_some_and(|n| n.back)));
            }
            TELL => {
                let said = match r.int().ok_or(-1)? {
                    TEXT => Some(r.str().ok_or(-1)?.to_owned()),
                    _ => None,
                };
                if let Some(n) = notice {
                    n.said = Some(said);
                }
            }
            _ => return Err(-1),
        }
        Ok(())
    }
}

impl Game {
    /// Runs the Java event of a join or quit and gives the message its plugins leave.
    pub(crate) fn notice_through_java(
        &self,
        id: i32,
        message: Option<Component>,
        changed: bool,
        back: bool,
        call: impl FnOnce(magnetite_jvm::Bridge),
    ) -> Option<Component> {
        let Some(b) = self.bridge else {
            return message;
        };
        let json = |m: &Component| m.to_json().to_string();
        let notice = Notice {
            given: changed.then(|| message.as_ref().map(json)),
            back,
            said: None,
        };
        self.host.notices.lock().insert(id, notice);
        crate::world_access::plugin_code(self, || call(b));
        let said = self.host.notices.lock().remove(&id).and_then(|n| n.said);
        match said {
            Some(said) => said.map(|json| Component::from_json_str(&json)),
            None => message,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_begins_with_the_rust_message_and_tells_the_result() {
        let s = crate::game::test_server::TestServer::new("notices");
        let host = &s.game.host;
        let ask = |ints: &[i32], text: Option<&str>| {
            let mut w = WireWriter::new();
            for &i in ints {
                w.int(i);
            }
            if let Some(t) = text {
                w.str(t);
            }
            let bytes = w.finish();
            let mut out = WireWriter::new();
            host.plugin_notice(&mut WireReader::new(&bytes), &mut out)
                .expect("known call");
            out.finish()
        };
        let first = |given, back| {
            let said = None;
            host.notices.lock().insert(7, Notice { given, back, said });
            let answer = ask(&[GET, 7], None);
            let mut r = WireReader::new(&answer);
            let kind = r.int().expect("kind");
            let text = (kind == TEXT).then(|| r.str().expect("text").to_owned());
            (kind, text, r.int().expect("flag"))
        };
        assert_eq!(first(None, false), (USUAL, None, 0));
        assert_eq!(first(Some(None), true), (HIDDEN, None, 1));
        assert_eq!(
            first(Some(Some("\"hi\"".into())), true),
            (TEXT, Some("\"hi\"".into()), 1)
        );
        ask(&[TELL, 7, TEXT], Some("\"bye\""));
        assert_eq!(host.notices.lock()[&7].said, Some(Some("\"bye\"".into())));
        ask(&[TELL, 7, HIDDEN], None);
        assert_eq!(host.notices.lock()[&7].said, Some(None));
        // A player nobody waits for has no message.
        ask(&[TELL, 8, HIDDEN], None);
        assert_eq!(WireReader::new(&ask(&[GET, 8], None)).int(), Some(USUAL));
    }
}
