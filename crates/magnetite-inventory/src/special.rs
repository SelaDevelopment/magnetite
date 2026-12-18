// Special crafting recipes that compute their result from the grid.

use crate::recipe::{Grid, Ingredient, Special};
use crate::stack::{self, component, set_component};
use magnetite_protocol::types::{
    ComponentValue, FireworkExplosion, Fireworks, ItemStack, ItemStackTemplate, PotDecorations,
    PotionContents,
};

type Parts = [(String, Ingredient)];

fn part<'a>(parts: &'a Parts, name: &str) -> Option<&'a Ingredient> {
    parts.iter().find(|(k, _)| k == name).map(|(_, i)| i)
}

fn test(parts: &Parts, name: &str, s: &ItemStack) -> bool {
    part(parts, name).is_some_and(|i| i.test(s))
}

/// Grid without empty rows and columns around the items.
fn trimmed<'a>(g: &Grid<'a>) -> (usize, usize, Vec<&'a ItemStack>) {
    let mut rows: Vec<usize> = Vec::new();
    let mut cols: Vec<usize> = Vec::new();
    for y in 0..g.h {
        for x in 0..g.w {
            if !g.cells[y * g.w + x].is_empty() {
                rows.push(y);
                cols.push(x);
            }
        }
    }
    let (Some(&y0), Some(&y1), Some(&x0), Some(&x1)) = (
        rows.iter().min(),
        rows.iter().max(),
        cols.iter().min(),
        cols.iter().max(),
    ) else {
        return (0, 0, Vec::new());
    };
    let mut out = Vec::new();
    for y in y0..=y1 {
        for x in x0..=x1 {
            out.push(&g.cells[y * g.w + x]);
        }
    }
    (x1 - x0 + 1, y1 - y0 + 1, out)
}

fn layer_count(s: &ItemStack) -> usize {
    match component(s, "banner_patterns") {
        Some(ComponentValue::BannerLayers(l)) => l.len(),
        _ => 0,
    }
}

fn explosion(s: &ItemStack) -> Option<&FireworkExplosion> {
    match component(s, "firework_explosion") {
        Some(ComponentValue::FireworkExplosion(e)) => Some(e),
        _ => None,
    }
}

fn written_generation(s: &ItemStack) -> Option<i32> {
    match component(s, "written_book_content") {
        Some(ComponentValue::WrittenBook(b)) => Some(b.generation),
        _ => None,
    }
}

fn is_banner(s: &ItemStack) -> bool {
    stack::in_tag(s.item, "minecraft:banners")
}

/// True when the grid fits the special recipe.
pub fn matches(kind: Special, parts: &Parts, g: &Grid) -> bool {
    let items = g.items();
    match kind {
        Special::Dye => {
            let mut target = 0;
            let mut dyes = 0;
            for s in &items {
                if test(parts, "target", s) {
                    target += 1;
                } else if dyes_with(parts, s).is_some() {
                    dyes += 1;
                } else {
                    return false;
                }
            }
            target == 1 && dyes >= 1
        }
        Special::BannerDuplicate => {
            if items.len() != 2 {
                return false;
            }
            let ok = |s: &ItemStack| test(parts, "banner", s);
            if !(ok(items[0]) && ok(items[1])) {
                return false;
            }
            let (a, b) = (layer_count(items[0]), layer_count(items[1]));
            (a == 0) != (b == 0) && a.max(b) <= 6
        }
        Special::BookCloning => {
            let mut source = 0;
            let mut copies = 0;
            for s in &items {
                if test(parts, "source", s) && written_generation(s).is_some_and(|g| g < 2) {
                    source += 1;
                } else if test(parts, "material", s) {
                    copies += 1;
                } else {
                    return false;
                }
            }
            source == 1 && copies >= 1
        }
        Special::FireworkRocket => {
            let (mut paper, mut powder) = (0, 0);
            for s in &items {
                if test(parts, "shell", s) {
                    paper += 1;
                } else if test(parts, "fuel", s) {
                    powder += 1;
                } else if !test(parts, "star", s) {
                    return false;
                }
            }
            paper == 1 && (1..=3).contains(&powder)
        }
        Special::FireworkStar => {
            let (mut powder, mut dyes, mut shape, mut trail, mut twinkle) = (0, 0, 0, 0, 0);
            for s in &items {
                if test(parts, "twinkle", s) {
                    twinkle += 1;
                } else if test(parts, "trail", s) {
                    trail += 1;
                } else if test(parts, "fuel", s) {
                    powder += 1;
                } else if dyes_with(parts, s).is_some() {
                    dyes += 1;
                } else if shape_of(parts, s).is_some() {
                    shape += 1;
                } else {
                    return false;
                }
            }
            powder == 1 && dyes >= 1 && shape <= 1 && trail <= 1 && twinkle <= 1
        }
        Special::FireworkStarFade => {
            let (mut stars, mut dyes) = (0, 0);
            for s in &items {
                if test(parts, "target", s) {
                    stars += 1;
                } else if dyes_with(parts, s).is_some() {
                    dyes += 1;
                } else {
                    return false;
                }
            }
            stars == 1 && dyes >= 1
        }
        Special::MapExtending => {
            let (w, h, cells) = trimmed(g);
            w == 3
                && h == 3
                && cells.iter().enumerate().all(|(i, s)| {
                    if i == 4 {
                        test(parts, "map", s)
                    } else {
                        test(parts, "material", s)
                    }
                })
        }
        Special::RepairItem => {
            items.len() == 2
                && items[0].item == items[1].item
                && items[0].count == 1
                && items[1].count == 1
                && stack::is_damageable(items[0])
        }
        Special::ShieldDecoration => {
            if items.len() != 2 {
                return false;
            }
            let (a, b) = (items[0], items[1]);
            let (shield, banner) = if test(parts, "target", a) {
                (a, b)
            } else {
                (b, a)
            };
            test(parts, "target", shield)
                && test(parts, "banner", banner)
                && component(shield, "banner_patterns").is_none()
                && component(shield, "base_color").is_none()
        }
        Special::Imbue => {
            let (w, h, cells) = trimmed(g);
            w == 3
                && h == 3
                && cells.iter().enumerate().all(|(i, s)| {
                    if i == 4 {
                        test(parts, "source", s)
                    } else {
                        test(parts, "material", s)
                    }
                })
        }
        Special::DecoratedPot => {
            let (w, h, cells) = trimmed(g);
            w == 3
                && h == 3
                && [0, 2, 4, 6, 8].iter().all(|&i| cells[i].is_empty())
                && ["back", "left", "right", "front"]
                    .iter()
                    .zip([1, 3, 5, 7])
                    .all(|(n, i)| test(parts, n, cells[i]))
        }
    }
}

/// Firework star shapes in the order of their ids.
pub(crate) const SHAPES: [&str; 5] = ["small_ball", "large_ball", "star", "creeper", "burst"];

// The shape an ingredient gives a firework star.
fn shape_of(parts: &Parts, s: &ItemStack) -> Option<i32> {
    SHAPES
        .iter()
        .position(|n| test(parts, n, s))
        .map(|i| i as i32)
}

// The color an ingredient dyes with.
fn dyes_with(parts: &Parts, s: &ItemStack) -> Option<usize> {
    test(parts, "dye", s).then(|| stack::dye_color(s)).flatten()
}

fn dye_rgb(items: &[&ItemStack], existing: Option<i32>) -> i32 {
    let mut total = [0i32; 3];
    let mut max_sum = 0;
    let mut count = 0;
    let mut add = |rgb: i32| {
        let c = [(rgb >> 16) & 255, (rgb >> 8) & 255, rgb & 255];
        for i in 0..3 {
            total[i] += c[i];
        }
        max_sum += c.iter().copied().max().unwrap_or(0);
        count += 1;
    };
    if let Some(e) = existing {
        add(e);
    }
    for s in items {
        if let Some(c) = stack::dye_color(s) {
            add(stack::diffuse_color(c));
        }
    }
    if count == 0 {
        return 0;
    }
    let avg = [total[0] / count, total[1] / count, total[2] / count];
    let avg_max = max_sum as f32 / count as f32;
    let max_avg = avg.iter().copied().max().unwrap_or(1).max(1) as f32;
    let f = |v: i32| ((v as f32 * avg_max / max_avg) as i32).clamp(0, 255);
    (f(avg[0]) << 16) | (f(avg[1]) << 8) | f(avg[2])
}

/// Result of the special recipe for the grid.
pub fn assemble(kind: Special, parts: &Parts, g: &Grid, result: &ItemStack) -> ItemStack {
    let items = g.items();
    match kind {
        Special::Dye => {
            let target = items.iter().find(|s| test(parts, "target", s)).copied();
            let dyes: Vec<&ItemStack> = items
                .iter()
                .copied()
                .filter(|s| test(parts, "dye", s))
                .collect();
            let Some(t) = target else {
                return result.clone();
            };
            let mut out = t.clone();
            out.count = 1;
            let existing = match component(t, "dyed_color") {
                Some(ComponentValue::Int(c)) => Some(*c),
                _ => None,
            };
            set_component(
                &mut out,
                "dyed_color",
                ComponentValue::Int(dye_rgb(&dyes, existing)),
            );
            out
        }
        Special::BannerDuplicate => {
            let src = items.iter().find(|s| layer_count(s) > 0).copied();
            src.map_or_else(|| result.clone(), |s| stack::with_count(s, 1))
        }
        Special::BookCloning => {
            let copies = items.iter().filter(|s| test(parts, "material", s)).count() as i32;
            let src = items.iter().find(|s| test(parts, "source", s)).copied();
            let Some(src) = src else {
                return result.clone();
            };
            let mut out = stack::with_count(src, copies);
            if let Some(ComponentValue::WrittenBook(b)) = component(&out, "written_book_content") {
                let mut b = b.clone();
                b.generation += 1;
                set_component(
                    &mut out,
                    "written_book_content",
                    ComponentValue::WrittenBook(b),
                );
            }
            out
        }
        Special::FireworkRocket => {
            let powder = items.iter().filter(|s| test(parts, "fuel", s)).count() as i32;
            let explosions: Vec<FireworkExplosion> =
                items.iter().filter_map(|s| explosion(s).cloned()).collect();
            let mut out = result.clone();
            set_component(
                &mut out,
                "fireworks",
                ComponentValue::Fireworks(Fireworks {
                    flight_duration: powder,
                    explosions,
                }),
            );
            out
        }
        Special::FireworkStar => {
            let mut e = FireworkExplosion {
                shape: 0,
                colors: Vec::new(),
                fade_colors: Vec::new(),
                has_trail: false,
                has_twinkle: false,
            };
            for s in &items {
                if let Some(sh) = shape_of(parts, s) {
                    e.shape = sh;
                } else if test(parts, "twinkle", s) {
                    e.has_twinkle = true;
                } else if test(parts, "trail", s) {
                    e.has_trail = true;
                } else if let Some(c) = dyes_with(parts, s) {
                    e.colors.push(stack::firework_color(c));
                }
            }
            let mut out = result.clone();
            set_component(
                &mut out,
                "firework_explosion",
                ComponentValue::FireworkExplosion(e),
            );
            out
        }
        Special::FireworkStarFade => {
            let colors: Vec<i32> = items
                .iter()
                .filter_map(|s| dyes_with(parts, s))
                .map(stack::firework_color)
                .collect();
            let star = items.iter().find(|s| test(parts, "target", s)).copied();
            let mut out = star.map_or_else(|| result.clone(), |s| stack::with_count(s, 1));
            if let Some(mut e) = explosion(&out).cloned() {
                e.fade_colors = colors;
                set_component(
                    &mut out,
                    "firework_explosion",
                    ComponentValue::FireworkExplosion(e),
                );
            }
            out
        }
        Special::MapExtending => {
            let (_, _, cells) = trimmed(g);
            let mut out = stack::with_count(cells[4], 1);
            set_component(&mut out, "map_post_processing", ComponentValue::VarInt(1));
            out
        }
        Special::RepairItem => {
            let (a, b) = (items[0], items[1]);
            let max = stack::max_damage(a);
            let left = (max - stack::damage(a)) + (max - stack::damage(b)) + max * 5 / 100;
            let mut out = stack::with_count(a, 1);
            stack::set_damage(&mut out, (max - left).max(0));
            let mut ench = stack::enchantments(a, false);
            for e in stack::enchantments(b, false) {
                match ench.iter_mut().find(|x| x.enchantment == e.enchantment) {
                    Some(x) => x.level = x.level.max(e.level),
                    None => ench.push(e),
                }
            }
            stack::set_enchantments(&mut out, ench, false);
            out
        }
        Special::ShieldDecoration => {
            let banner = items.iter().find(|s| test(parts, "banner", s)).copied();
            let shield = items.iter().find(|s| test(parts, "target", s)).copied();
            let (Some(b), Some(sh)) = (banner, shield) else {
                return result.clone();
            };
            let mut out = stack::with_count(sh, 1);
            if let Some(v) = component(b, "banner_patterns") {
                set_component(&mut out, "banner_patterns", v.clone());
            }
            let color = stack::item_name(b.item)
                .strip_prefix("minecraft:")
                .and_then(|n| n.strip_suffix("_banner"))
                .and_then(|c| stack::DYES.iter().position(|d| *d == c))
                .unwrap_or(0);
            set_component(&mut out, "base_color", ComponentValue::VarInt(color as i32));
            out
        }
        Special::Imbue => {
            let (_, _, cells) = trimmed(g);
            let mut out = result.clone();
            if let Some(ComponentValue::PotionContents(p)) = component(cells[4], "potion_contents")
            {
                let p: PotionContents = p.clone();
                set_component(
                    &mut out,
                    "potion_contents",
                    ComponentValue::PotionContents(p),
                );
            }
            out
        }
        Special::DecoratedPot => {
            let (_, _, cells) = trimmed(g);
            let side = |i: usize| {
                let s = cells[i];
                (!stack::is(s, "minecraft:brick")).then(|| ItemStackTemplate::new(s.item, 1))
            };
            let mut out = result.clone();
            set_component(
                &mut out,
                "pot_decorations",
                ComponentValue::PotDecorations(PotDecorations {
                    back: side(1),
                    left: side(3),
                    right: side(5),
                    front: side(7),
                }),
            );
            out
        }
    }
}

/// Fills the leftover items of a special craft.
pub fn remaining(kind: Special, g: &Grid, out: &mut [ItemStack]) {
    match kind {
        Special::BannerDuplicate => {
            for (i, s) in g.cells.iter().enumerate() {
                if !s.is_empty() && is_banner(s) && layer_count(s) > 0 {
                    out[i] = stack::with_count(s, 1);
                }
            }
        }
        Special::BookCloning => {
            for (i, s) in g.cells.iter().enumerate() {
                if written_generation(s).is_some() {
                    out[i] = stack::with_count(s, 1);
                }
            }
        }
        _ => {}
    }
}
