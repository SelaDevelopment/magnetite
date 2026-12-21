// Checks of the fetchprofile command with a local stand in service.

use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{beside, got, run, send, server};
use crate::profiles::tests::{FakeService, RISHON, TEXTURES};
use magnetite_command::lang::render;
use magnetite_command::lists::Profile;
use magnetite_protocol::packets::play::{PickItemFromEntity, SystemChat};
use magnetite_text::{ClickEvent, Component, Content};
use std::time::{Duration, Instant};

// Every click event of a message.
fn clicks(c: &Component) -> Vec<ClickEvent> {
    let own = c.style.click.as_deref().cloned();
    let args = match &c.content {
        Content::Translate { args, .. } => args.as_slice(),
        _ => &[],
    };
    let inner = args.iter().chain(&c.extra).flat_map(clicks);
    own.into_iter().chain(inner).collect()
}

// Ticks until a message came.
fn answer(s: &mut TestServer) -> Component {
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        s.game.profile_lookups();
        if let Some(m) = got::<SystemChat>(s).pop() {
            return m.message;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("no answer");
}

// A creative operator.
fn master(name: &str) -> (TestServer, i32) {
    let (mut s, id) = server(name);
    let link = s.game.views[&id].link.clone();
    let profile = Profile {
        uuid: link.uuid(),
        name: link.profile.name.clone(),
    };
    s.game.lists.lock().set_level(profile, 4);
    s.game.run_console_capture("gamemode creative @a");
    s.tick();
    s.drain();
    (s, id)
}

#[test]
fn profiles_are_looked_up_with_their_textures() {
    let (mut s, id) = master("fetchprofile-lookup");
    let service = FakeService::start(false);
    let profiles = s.game.host.profiles.get().expect("the profiles").clone();
    profiles.use_repository(service.repository());
    let ask = |s: &mut TestServer, uuid: &str| {
        s.game
            .run_command(Some(id), &format!("fetchprofile id {uuid}"));
        answer(s)
    };
    let found = ask(&mut s, RISHON);
    assert!(render(&found).starts_with("Resolved profile for ID"));
    let all = clicks(&found);
    assert_eq!(all.len(), 4);
    let Some(ClickEvent::RunCommand(give)) = all.get(1) else {
        panic!("a give command in {all:?}");
    };
    assert!(give.starts_with("give @s minecraft:player_head[profile={"));
    assert!(give.contains(TEXTURES));
    let asked = service.paths().len();
    assert_eq!(render(&ask(&mut s, RISHON)), render(&found));
    assert_eq!(service.paths().len(), asked, "the second answer is kept");
    let nobody = "00000000-0000-4000-8000-000000000001";
    let missing = render(&ask(&mut s, nobody));
    assert_eq!(
        missing,
        format!("Failed to resolve profile for ID {nobody}")
    );
}

#[test]
fn only_avatars_have_a_profile() {
    let (mut s, id) = master("fetchprofile-entity");
    let [x, y, z] = beside(&mut s, id).map(f64::from);
    let pig = s.game.summon("minecraft:pig", [x, y, z]).expect("a pig");
    let spot = [x + 0.5, y, z + 0.5];
    let mut doll = magnetite_nbt::Compound::new();
    doll.insert("profile".into(), "Steve".into());
    let kind = "minecraft:mannequin";
    let doll = s.game.cmd_summon_with(kind, spot, &doll).expect("a doll");
    s.tick();
    s.drain();
    let line = |target: &str| format!("fetchprofile entity @e[type={target},limit=1]");
    s.game.run_command(Some(id), &line("pig"));
    assert_eq!(render(&answer(&mut s)), "Entity Pig has no profile");
    s.game.run_command(Some(id), &line("mannequin"));
    let shown = clicks(&answer(&mut s));
    assert!(matches!(&shown[0], ClickEvent::CopyToClipboard(t) if t.contains("Steve")));
    for (entity, told) in [(doll, true), (pig, false)] {
        let packet = PickItemFromEntity {
            id: entity,
            include_data: true,
        };
        let out = run(&mut s, id, &|| {}, &|ctx| send(ctx, &packet)).1;
        s.game.apply_effects(out.effects);
        assert_eq!(!got::<SystemChat>(&mut s).is_empty(), told);
    }
}
