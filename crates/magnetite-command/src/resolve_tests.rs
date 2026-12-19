use super::*;
use crate::advancement::Advancement;
use crate::args::GameMode;
use crate::lang::render;
use crate::score::{Objective, RenderType};
use crate::selector::Facts;
use uuid::Uuid;

#[derive(Default)]
struct Place {
    state: CommandState,
    people: Vec<Target>,
}

impl Facts for Place {
    fn cmd(&self) -> &CommandState {
        &self.state
    }

    fn nbt(&self, _: i32) -> Option<Compound> {
        None
    }

    fn body(&self, t: &Target) -> [[f64; 3]; 2] {
        [t.pos; 2]
    }

    fn level(&self, _: i32) -> i32 {
        0
    }

    fn earned(&self, _: i32, _: &Advancement, _: Option<&str>) -> bool {
        false
    }

    fn holds(&self, _: &str, _: &Target) -> Option<bool> {
        None
    }
}

impl Lookup for Place {
    fn find(&self, s: &Selector, by: &Source, _: &str) -> Result<Vec<Target>, CommandError> {
        Ok(s.resolve(by, &self.people, 1, self))
    }

    fn who(&self, id: i32) -> Option<Target> {
        self.people.iter().find(|t| t.id == id).cloned()
    }

    fn state(&self) -> &CommandState {
        &self.state
    }

    fn entity_data(&self, who: &Target) -> Option<Compound> {
        crate::snbt::parse_compound(&format!("{{Id:{},Name:'{{text:\"x\"}}'}}", who.id)).ok()
    }

    fn block_data(&self, at: [i32; 3]) -> Option<Compound> {
        (at == [1, 2, 3]).then(|| crate::snbt::parse_compound("{Lock:'key'}").ok())?
    }

    fn shown_name(&self, who: &Target) -> Component {
        text(&who.name).color(NamedColor::Red)
    }
}

fn place() -> Place {
    let person = |id: i32, name: &str| Target {
        id,
        uuid: Uuid::from_u128(id as u128),
        name: name.into(),
        kind: "minecraft:player".into(),
        pos: [f64::from(id), 64.0, 0.0],
        rot: [0.0; 2],
        game_mode: Some(GameMode::Survival),
    };
    let mut p = Place {
        people: vec![person(1, "Ann"), person(2, "Bob")],
        ..Default::default()
    };
    p.state.scoreboard.add_objective(Objective {
        name: "kills".into(),
        criteria: "dummy".into(),
        display_name: text("kills"),
        render: RenderType::Integer,
        auto_update: false,
        format: None,
    });
    p.state.scoreboard.set_score("Ann", "kills", 3, None);
    p.state.scoreboard.set_score("Bob", "kills", 8, None);
    let data = "{a:1,list:['x','y'],shown:{text:'deep',color:'gold'},bad:7}";
    let data = crate::snbt::parse_compound(data).unwrap();
    p.state.storage_set("test:data", data);
    p
}

fn source() -> Source {
    Source {
        player: Some(1),
        ..Source::console()
    }
}

fn fill(p: &Place, given: &str) -> R {
    let by = source();
    let given = Component::from_nbt(&crate::snbt::parse(given).unwrap());
    Resolver::new(p, &by, "minecraft:overworld").fill(&given)
}

fn shown(p: &Place, given: &str) -> String {
    fill(p, given).map_or_else(|e| render(&e.0), |c| render(&c))
}

#[test]
fn scores_come_from_holders_and_selectors() {
    let mut p = place();
    let score = |name: &str| format!("{{score:{{name:'{name}',objective:'kills'}}}}");
    assert_eq!(shown(&p, &score("Bob")), "8");
    assert_eq!(shown(&p, &score("@s")), "3");
    assert_eq!(shown(&p, &score("*")), "3");
    assert_eq!(shown(&p, &score("Nobody")), "");
    assert_eq!(shown(&p, "{score:{name:'Bob',objective:'none'}}"), "");
    let many = fill(&p, &score("@a")).expect_err("two players match");
    assert!(
        matches!(&many.0.content, Content::Translate { key, .. } if key == "argument.entity.toomany")
    );
    let blank = Some(ScoreNumberFormat::Blank);
    p.state.scoreboard.set_score_format("Bob", "kills", blank);
    assert_eq!(shown(&p, &score("Bob")), "");
}

#[test]
fn selectors_show_names_with_a_separator() {
    let p = place();
    let all = fill(&p, "{selector:'@a',bold:true}").unwrap();
    assert_eq!(render(&all), "Ann, Bob");
    assert_eq!(all.style.bold, Some(true));
    assert_eq!(all.extra[1].style.color, Some(NamedColor::Gray.into()));
    assert_eq!(
        shown(&p, "{selector:'@a',separator:' and '}"),
        "Ann and Bob"
    );
    let one = fill(&p, "{selector:'@s',italic:true}").unwrap();
    assert_eq!(one.style.color, Some(NamedColor::Red.into()));
    assert_eq!(one.style.italic, Some(true));
    let blue = fill(&p, "{selector:'@s',color:'blue'}").unwrap();
    assert_eq!(blue.style.color, Some(NamedColor::Blue.into()));
    assert_eq!(shown(&p, "{selector:'@a[name=Zed]'}"), "");
}

#[test]
fn data_comes_from_storage_blocks_and_entities() {
    let p = place();
    assert_eq!(shown(&p, "{nbt:'a',storage:'test:data'}"), "1");
    assert_eq!(
        shown(&p, "{nbt:'list[]',storage:'test:data'}"),
        "\"x\", \"y\""
    );
    let parts = "{nbt:'list[]',storage:'test:data',interpret:true,separator:'/'}";
    assert_eq!(shown(&p, parts), "x/y");
    let deep = fill(&p, "{nbt:'shown',storage:'test:data',interpret:true}").unwrap();
    assert_eq!(render(&deep), "deep");
    assert_eq!(deep.style.color, Some(NamedColor::Gold.into()));
    assert_eq!(
        shown(&p, "{nbt:'bad',storage:'test:data',interpret:true}"),
        ""
    );
    assert_eq!(shown(&p, "{nbt:'none',storage:'test:data'}"), "");
    assert_eq!(shown(&p, "{nbt:'Id',entity:'@a'}"), "1, 2");
    assert_eq!(shown(&p, "{nbt:'Lock',block:'1 2 3'}"), "\"key\"");
    assert_eq!(shown(&p, "{nbt:'Lock',block:'4 2 3'}"), "");
}

#[test]
fn plain_data_has_no_colors() {
    let p = place();
    let rich = fill(&p, "{nbt:'a',storage:'test:data'}").unwrap();
    let plain = fill(&p, "{nbt:'a',storage:'test:data',plain:true}").unwrap();
    let colored = |c: &Component| c.extra.iter().any(|e| e.style.color.is_some());
    assert!(colored(&rich) && !colored(&plain));
}

#[test]
fn parts_are_filled_in_everywhere() {
    let p = place();
    let given = "{translate:'%s hit %s',with:[{selector:'@s'},{score:{name:'Bob',objective:'kills'}}],\
                 extra:['!',{selector:'@s'}],hover_event:{action:'show_text',value:{selector:'@a'}}}";
    let out = fill(&p, given).unwrap();
    assert_eq!(render(&out), "Ann hit 8!Ann");
    let Some(HoverEvent::Text(tip)) = out.style.hover.as_deref() else {
        panic!("no tip");
    };
    assert_eq!(render(tip), "Ann, Bob");
    assert!(!unfilled(&out));
}

#[test]
fn texts_without_parts_stay_the_same() {
    let p = place();
    let given = "{text:'a',color:'red',extra:[{translate:'x.y',with:['1']},{keybind:'key.jump'}]}";
    let plain = Component::from_nbt(&crate::snbt::parse(given).unwrap());
    assert!(!unfilled(&plain));
    assert_eq!(fill(&p, given).unwrap(), plain);
}

#[test]
fn data_that_names_itself_ends() {
    let mut p = place();
    let own = "{loop:{nbt:'loop',storage:'test:own',interpret:true}}";
    let own = crate::snbt::parse_compound(own).unwrap();
    p.state.storage_set("test:own", own);
    let out = fill(&p, "{nbt:'loop',storage:'test:own',interpret:true}").unwrap();
    assert!(unfilled(&out));
}
