// Sections plugins replace land like blocks set one by one.

use super::*;
use crate::game::test_server::TestServer;

const Y: i32 = 6;

fn state(name: &str) -> u32 {
    blocks::default_state(name).unwrap_or_else(|| panic!("{name}"))
}

fn section(of: impl Fn(usize) -> u32) -> PalettedContainer {
    let all: Vec<u32> = (0..4096).map(of).collect();
    PalettedContainer::from_values(Kind::Blocks, &all)
}

fn write(seen: &PalettedContainer, made: &PalettedContainer) -> SectionWrite {
    SectionWrite {
        chunk: ChunkPos::new(0, 0),
        y: Y,
        seen: seen.clone(),
        made: made.clone(),
    }
}

fn server(name: &str) -> TestServer {
    let mut s = TestServer::new(name);
    s.game.ensure_chunk(ChunkPos::new(0, 0));
    s
}

#[test]
fn a_replaced_section_shows_every_new_block() {
    let mut s = server("sections-new");
    let (air, stone, glass) = (0, state("stone"), state("glass"));
    let made = section(|i| [air, stone, glass][i % 3]);
    s.game.land_sections(vec![write(&section(|_| air), &made)]);
    for cell in 0..4096 {
        let at = pos_of(ChunkPos::new(0, 0), Y, cell);
        assert_eq!(s.game.bs(at), [air, stone, glass][cell % 3], "{at:?}");
    }
}

#[test]
fn blocks_the_server_changed_meanwhile_stay() {
    let mut s = server("sections-merge");
    let (stone, dirt) = (state("stone"), state("dirt"));
    let kept = pos_of(ChunkPos::new(0, 0), Y, 77);
    s.game.apply_bulk_blocks(&[(kept, dirt)]);
    // The plugin saw air there and changed another block.
    let made = section(|i| if i == 1234 { stone } else { 0 });
    s.game.land_sections(vec![write(&section(|_| 0), &made)]);
    assert_eq!(s.game.bs(kept), dirt);
    assert_eq!(s.game.bs(pos_of(ChunkPos::new(0, 0), Y, 1234)), stone);
}

#[test]
fn sections_bring_and_take_block_entities() {
    let mut s = server("sections-tiles");
    let at = pos_of(ChunkPos::new(0, 0), Y, 300);
    let empty = section(|_| 0);
    let chest = section(|i| if i == 300 { state("chest") } else { 0 });
    let has = |s: &mut TestServer| {
        s.game
            .with_level(|l| magnetite_block::Level::block_entity(l, at).is_some())
    };
    s.game.land_sections(vec![write(&empty, &chest)]);
    assert!(has(&mut s));
    s.game.land_sections(vec![write(&chest, &empty)]);
    assert!(!has(&mut s));
}

#[test]
fn a_large_edit_gets_the_light_of_a_small_one() {
    let lamp = state("glowstone");
    let empty = section(|_| 0);
    let made = section(|i| if i == 2184 { lamp } else { 0 });
    let full = section(|_| state("stone"));
    let light = |s: &mut TestServer| {
        let near = pos_of(ChunkPos::new(0, 0), Y, 2185);
        s.game
            .with_level(|l| magnetite_block::Level::block_light(l, near))
    };
    let mut s = server("sections-light");
    s.game.land_sections(vec![write(&empty, &made)]);
    let small = light(&mut s);
    assert_eq!(small, 14);
    // More blocks than one drain lights at once.
    let mut s = server("sections-queue");
    let other = |x| SectionWrite {
        chunk: ChunkPos::new(x, 0),
        y: Y,
        seen: empty.clone(),
        made: full.clone(),
    };
    s.game
        .land_sections(vec![write(&empty, &made), other(4), other(5)]);
    assert_eq!(light(&mut s), 0);
    let until = Instant::now() + Duration::from_secs(60);
    while s.game.light_while_idle(until) {}
    assert_eq!(light(&mut s), small);
}

#[test]
fn a_chunk_near_queued_light_is_lit_before_it_unloads() {
    let mut s = server("sections-near");
    let full = section(|_| state("stone"));
    let empty = section(|_| 0);
    let far = |x| SectionWrite {
        chunk: ChunkPos::new(x, 0),
        y: Y,
        seen: empty.clone(),
        made: full.clone(),
    };
    s.game.land_sections(vec![far(0), far(1), far(9)]);
    s.game.flush_light_near(ChunkPos::new(0, 0));
    let ops = s.game.host.ops.lock();
    let left: Vec<ChunkPos> = ops
        .world
        .light
        .iter()
        .map(|(_, c)| chunk_of(c[0].pos))
        .collect();
    assert_eq!(left, vec![ChunkPos::new(9, 0)]);
}

#[test]
fn a_wanted_chunk_loads_in_a_later_tick_and_stays() {
    let mut s = server("sections-ask");
    let at = ChunkPos::new(40, 40);
    assert_eq!(s.game.ask_chunks(&[(at, true)]), vec![false]);
    let mut loaded = false;
    for _ in 0..400 {
        s.tick();
        loaded = s.game.chunks.contains_key(&at);
        if loaded {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(loaded);
    for _ in 0..80 {
        s.tick();
    }
    assert_eq!(s.game.ask_chunks(&[(at, false)]), vec![true]);
}
