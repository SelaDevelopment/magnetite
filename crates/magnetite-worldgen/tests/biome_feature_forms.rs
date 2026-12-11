// Feature lists of a data pack biome in every form the vanilla holder set codec reads.

use magnetite_worldgen::feature::{FeatureOrder, biome_features, placed};
use serde_json::json;
use std::collections::HashMap;

#[test]
fn tags_and_inline_features_fill_a_pack_biome() {
    let tag = |v: serde_json::Value| serde_json::to_vec(&json!({ "values": v })).unwrap();
    let mut files = HashMap::new();
    files.insert(
        "tags/worldgen/placed_feature/formtest:trees.json".to_owned(),
        tag(json!([
            "minecraft:trees_plains",
            "#formtest:more",
            {"id": "formtest:missing", "required": false}
        ])),
    );
    files.insert(
        "tags/worldgen/placed_feature/formtest:more.json".to_owned(),
        tag(json!(["minecraft:ore_dirt", "minecraft:trees_plains"])),
    );
    magnetite_data::files::set_overlay(files);
    let inline = json!({
        "feature": "minecraft:ore_dirt",
        "placement": [{"type": "minecraft:count", "count": 2}]
    });
    let id = magnetite_data::biomes::add(
        "formtest:mixed",
        json!({"features": [
            [],
            "#formtest:trees",
            ["minecraft:ore_gravel", inline],
            ["minecraft:ore_granite_upper"]
        ]}),
        Vec::new(),
    );
    let lists = &biome_features()[id as usize];
    let own = format!("#inline/{id}/2/1");
    let want: Vec<Vec<String>> = vec![
        vec![],
        vec!["trees_plains".into(), "ore_dirt".into()],
        vec!["ore_gravel".into(), own.clone()],
        vec!["ore_granite_upper".into()],
    ];
    assert_eq!(lists.steps, want);
    assert!(lists.set.contains("trees_plains") && lists.set.contains(&own));
    // The inline feature is a placed feature of its own under that name.
    assert_eq!(placed(&own).name, own);
    // Vanilla biomes keep their plain lists and sort together with the pack biome.
    let plains = magnetite_data::biomes::id_of("minecraft:plains").expect("plains");
    assert!(
        biome_features()[plains as usize]
            .set
            .contains("trees_plains")
    );
    let order = FeatureOrder::build(&[plains, id]).expect("no cycle");
    assert!(order.steps[2].index.contains_key(&own));
    assert!(order.steps[1].index.contains_key("trees_plains"));
}
