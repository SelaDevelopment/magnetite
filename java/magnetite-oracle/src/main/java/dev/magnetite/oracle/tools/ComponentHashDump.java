package dev.magnetite.oracle.tools;

import com.google.common.hash.HashCode;
import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.mojang.serialization.DynamicOps;
import com.mojang.serialization.JsonOps;
import dev.magnetite.extractor.VanillaContext;
import java.nio.file.Files;
import java.nio.file.Path;
import net.minecraft.core.component.DataComponentType;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.util.HashOps;

/** Writes the CRC32C hash of sample component values, as client container clicks send them. */
public final class ComponentHashDump {
    private ComponentHashDump() {}

    private static final String[][] CASES = {
        {"minecraft:damage", "5"},
        {"minecraft:repair_cost", "3"},
        {"minecraft:custom_name", "\"Hi\""},
        {"minecraft:enchantments", "{\"minecraft:sharpness\":3}"},
        {"minecraft:potion_contents", "{\"potion\":\"minecraft:strong_healing\",\"custom_color\":255,\"custom_name\":\"x\"}"},
        {"minecraft:potion_contents", "{\"potion\":\"minecraft:water\"}"},
        {"minecraft:attribute_modifiers", "[{\"type\":\"minecraft:attack_damage\",\"id\":\"minecraft:base_attack_damage\",\"amount\":6.0,\"operation\":\"add_value\",\"slot\":\"mainhand\"}]"},
        {"minecraft:written_book_content", "{\"title\":\"T\",\"author\":\"A\",\"pages\":[\"p1\",\"p2\"],\"generation\":1}"},
        {"minecraft:firework_explosion", "{\"shape\":\"star\",\"colors\":[16711680],\"fade_colors\":[255],\"has_trail\":true,\"has_twinkle\":false}"},
        {"minecraft:fireworks", "{\"flight_duration\":2,\"explosions\":[{\"shape\":\"large_ball\",\"colors\":[255],\"fade_colors\":[],\"has_trail\":false,\"has_twinkle\":true}]}"},
        {"minecraft:enchantment_glint_override", "true"},
        {"minecraft:minimum_attack_charge", "0.5"},
        {"minecraft:note_block_sound", "\"minecraft:custom\""},
        {"minecraft:tooltip_display", "{\"hide_tooltip\":true,\"hidden_components\":[\"minecraft:damage\"]}"},
        {"minecraft:food", "{\"nutrition\":4,\"saturation\":2.5,\"can_always_eat\":true}"},
        {"minecraft:use_cooldown", "{\"seconds\":1.5,\"cooldown_group\":\"minecraft:foo\"}"},
        {"minecraft:custom_model_data", "{\"floats\":[1.0],\"flags\":[true],\"strings\":[\"a\"],\"colors\":[255]}"},
        {"minecraft:suspicious_stew_effects", "[{\"id\":\"minecraft:speed\",\"duration\":100}]"},
        {"minecraft:rarity", "\"epic\""},
        {"minecraft:enchantable", "{\"value\":5}"},
        {"minecraft:bundle_contents", "[{\"id\":\"minecraft:stone\",\"count\":3}]"},
        {"minecraft:container", "[{\"slot\":0,\"item\":{\"id\":\"minecraft:stone\",\"count\":3}}]"},
        {"minecraft:damage_resistant", "{\"types\":\"#minecraft:is_fire\"}"},
        {"minecraft:repairable", "{\"items\":\"#minecraft:planks\"}"},
        {"minecraft:repairable", "{\"items\":[\"minecraft:stone\",\"minecraft:dirt\"]}"},
        {"minecraft:provides_banner_patterns", "\"#minecraft:pattern_item/flower\""},
        {"minecraft:banner_patterns", "[{\"pattern\":\"minecraft:stripe_top\",\"color\":\"red\"}]"},
        {"minecraft:tool", "{\"rules\":[{\"blocks\":\"#minecraft:mineable/pickaxe\",\"speed\":8.0,\"correct_for_drops\":true},{\"blocks\":[\"minecraft:stone\",\"minecraft:dirt\"]},{\"blocks\":\"minecraft:cobweb\",\"correct_for_drops\":false}],\"default_mining_speed\":2.0,\"damage_per_block\":2,\"can_destroy_blocks_in_creative\":false}"},
        {"minecraft:tool", "{\"rules\":[]}"},
        {"minecraft:weapon", "{\"item_damage_per_attack\":2,\"disable_blocking_for_seconds\":5.0}"},
        {"minecraft:weapon", "{}"},
        {"minecraft:attack_range", "{\"min_reach\":1.0,\"max_reach\":4.0,\"min_creative_reach\":0.5,\"max_creative_reach\":6.0,\"hitbox_margin\":0.2,\"mob_factor\":1.5}"},
        {"minecraft:attack_range", "{}"},
        {"minecraft:equippable", "{\"slot\":\"head\",\"equip_sound\":\"minecraft:item.armor.equip_iron\",\"asset_id\":\"minecraft:iron\",\"camera_overlay\":\"minecraft:misc/pumpkinblur\",\"allowed_entities\":[\"minecraft:horse\",\"minecraft:donkey\"],\"dispensable\":false,\"swappable\":false,\"damage_on_hurt\":false,\"equip_on_interact\":true,\"can_be_sheared\":true,\"shearing_sound\":\"minecraft:entity.sheep.shear\"}"},
        {"minecraft:equippable", "{\"slot\":\"body\",\"allowed_entities\":\"minecraft:horse\"}"},
        {"minecraft:equippable", "{\"slot\":\"offhand\",\"allowed_entities\":\"#minecraft:can_wear_horse_armor\",\"equip_sound\":{\"sound_id\":\"minecraft:custom\",\"range\":8.0}}"},
        {"minecraft:equippable", "{\"slot\":\"chest\"}"},
        {"minecraft:equippable", "{\"slot\":\"saddle\",\"equip_sound\":\"minecraft:item.armor.equip_generic\",\"shearing_sound\":\"minecraft:item.shears.snip\"}"},
        {"minecraft:consumable", "{\"consume_seconds\":2.0,\"animation\":\"drink\",\"sound\":\"minecraft:entity.generic.drink\",\"has_consume_particles\":false,\"on_consume_effects\":[{\"type\":\"minecraft:apply_effects\",\"effects\":[{\"id\":\"minecraft:speed\",\"amplifier\":1,\"duration\":200,\"ambient\":true,\"show_particles\":false,\"show_icon\":false},{\"id\":\"minecraft:poison\",\"hidden_effect\":{\"duration\":100}}],\"probability\":0.5},{\"type\":\"minecraft:remove_effects\",\"effects\":\"minecraft:poison\"},{\"type\":\"minecraft:remove_effects\",\"effects\":[\"minecraft:poison\",\"minecraft:speed\"]},{\"type\":\"minecraft:clear_all_effects\"},{\"type\":\"minecraft:teleport_randomly\",\"diameter\":8.0,\"directional_particles\":false},{\"type\":\"minecraft:teleport_randomly\"},{\"type\":\"minecraft:play_sound\",\"sound\":\"minecraft:entity.generic.eat\"}]}"},
        {"minecraft:consumable", "{}"},
        {"minecraft:consumable", "{\"animation\":\"spear\",\"on_consume_effects\":[{\"type\":\"minecraft:apply_effects\",\"effects\":[{\"id\":\"minecraft:speed\"}]}]}"},
        {"minecraft:death_protection", "{\"death_effects\":[{\"type\":\"minecraft:clear_all_effects\"},{\"type\":\"minecraft:apply_effects\",\"effects\":[{\"id\":\"minecraft:speed\",\"amplifier\":1,\"duration\":200,\"ambient\":true,\"show_particles\":false,\"show_icon\":false}]}]}"},
        {"minecraft:death_protection", "{}"},
        {"minecraft:blocks_attacks", "{\"block_delay_seconds\":0.5,\"disable_cooldown_scale\":2.0,\"damage_reductions\":[{\"horizontal_blocking_angle\":45.0,\"type\":\"#minecraft:is_fire\",\"base\":1.0,\"factor\":0.5},{\"base\":0.0,\"factor\":1.0},{\"type\":[\"minecraft:arrow\",\"minecraft:cactus\"],\"base\":2.0,\"factor\":0.0}],\"item_damage\":{\"threshold\":2.0,\"base\":1.0,\"factor\":0.5},\"bypassed_by\":\"#minecraft:bypasses_armor\",\"block_sound\":\"minecraft:item.shield.block\",\"disabled_sound\":\"minecraft:item.shield.break\"}"},
        {"minecraft:blocks_attacks", "{}"},
        {"minecraft:blocks_attacks", "{\"damage_reductions\":[],\"bypassed_by\":\"minecraft:arrow\"}"},
        {"minecraft:piercing_weapon", "{\"deals_knockback\":false,\"dismounts\":true,\"sound\":\"minecraft:item.trident.throw\",\"hit_sound\":\"minecraft:item.trident.hit\"}"},
        {"minecraft:piercing_weapon", "{}"},
        {"minecraft:kinetic_weapon", "{\"contact_cooldown_ticks\":5,\"delay_ticks\":2,\"dismount_conditions\":{\"max_duration_ticks\":10,\"min_speed\":1.0,\"min_relative_speed\":2.0},\"knockback_conditions\":{\"max_duration_ticks\":5},\"damage_conditions\":{\"max_duration_ticks\":3,\"min_speed\":0.5},\"forward_movement\":0.5,\"damage_multiplier\":2.0,\"sound\":\"minecraft:item.trident.throw\",\"hit_sound\":\"minecraft:item.trident.hit\"}"},
        {"minecraft:kinetic_weapon", "{}"},
        {"minecraft:attack_animation", "{\"type\":\"stab\",\"duration\":10}"},
        {"minecraft:attack_animation", "{}"},
        {"minecraft:interact_animation", "{\"type\":\"none\"}"},
        {"minecraft:interact_animation", "{\"type\":\"whack\",\"duration\":6}"},
        {"minecraft:use_effects", "{\"can_sprint\":true,\"interact_vibrations\":false,\"speed_multiplier\":0.5}"},
        {"minecraft:use_effects", "{}"},
        {"minecraft:potion_contents", "{\"potion\":\"minecraft:swiftness\",\"custom_effects\":[{\"id\":\"minecraft:speed\",\"amplifier\":1,\"duration\":200,\"ambient\":true,\"show_particles\":false,\"show_icon\":false},{\"id\":\"minecraft:poison\",\"amplifier\":2,\"duration\":7}]}"},
        {"minecraft:potion_contents", "{\"custom_effects\":[{\"id\":\"minecraft:speed\"}]}"},
        {"minecraft:potion_contents", "{}"},
        {"minecraft:trim", "{\"material\":\"minecraft:amethyst\",\"pattern\":\"minecraft:sentry\"}"},
        {"minecraft:trim", "{\"material\":{\"palette_id\":\"minecraft:custom\",\"description\":\"Mat\"},\"pattern\":{\"asset_id\":\"minecraft:custom\",\"description\":\"Pat\",\"decal\":true}}"},
        {"minecraft:trim", "{\"material\":\"minecraft:copper\",\"pattern\":{\"asset_id\":\"minecraft:custom\",\"description\":{\"text\":\"P\",\"color\":\"red\"}}}"},
        {"minecraft:provides_trim_material", "\"minecraft:diamond\""},
        {"minecraft:provides_trim_material", "{\"palette_id\":\"minecraft:custom\",\"description\":\"Mat\"}"},
        {"minecraft:jukebox_playable", "\"minecraft:cat\""},
        {"minecraft:instrument", "\"minecraft:ponder_goat_horn\""},
        {"minecraft:instrument", "{\"sound_event\":\"minecraft:item.goat_horn.sound.0\",\"use_duration\":7.0,\"range\":256.0,\"description\":\"Horn\"}"},
        {"minecraft:instrument", "{\"sound_event\":{\"sound_id\":\"minecraft:x\"},\"use_duration\":7.0,\"range\":256.0,\"durability_damage\":3,\"description\":\"Horn\"}"},
        {"minecraft:lodestone_tracker", "{\"target\":{\"dimension\":\"minecraft:overworld\",\"pos\":[1,64,-3]},\"tracked\":false}"},
        {"minecraft:lodestone_tracker", "{}"},
        {"minecraft:break_sound", "\"minecraft:block.stone.break\""},
        {"minecraft:break_sound", "{\"sound_id\":\"minecraft:custom\",\"range\":16.0}"},
        {"minecraft:break_sound", "{\"sound_id\":\"minecraft:custom\"}"},
        {"minecraft:painting/variant", "\"minecraft:kebab\""},
        {"minecraft:profile", "\"Steve\""},
        {"minecraft:profile", "{\"name\":\"Steve\",\"id\":[1,2,3,4],\"properties\":[{\"name\":\"textures\",\"value\":\"v\",\"signature\":\"s\"},{\"name\":\"a\",\"value\":\"b\"}],\"texture\":\"minecraft:foo\",\"cape\":\"minecraft:bar\",\"elytra\":\"minecraft:baz\",\"model\":\"slim\"}"},
        {"minecraft:profile", "{\"name\":\"Steve\",\"id\":[1,2,3,-4],\"model\":\"wide\"}"},
        {"minecraft:profile", "{\"id\":[1,2,3,4]}"},
        {"minecraft:profile", "{\"name\":\"Alex\",\"properties\":[{\"name\":\"t\",\"value\":\"v\"}]}"},
        {"minecraft:profile", "{\"name\":\"Alex\",\"id\":[5,6,7,8]}"},
        {"minecraft:profile", "{\"properties\":[{\"name\":\"t\",\"value\":\"v\"}],\"texture\":\"minecraft:foo\"}"},
        {"minecraft:profile", "{}"},
        {"minecraft:bees", "[{\"entity_data\":{\"id\":\"minecraft:bee\",\"CustomName\":\"x\"},\"ticks_in_hive\":10,\"min_ticks_in_hive\":20},{\"entity_data\":{\"id\":\"minecraft:bee\"},\"ticks_in_hive\":0,\"min_ticks_in_hive\":600}]"},
        {"minecraft:entity_data", "{\"id\":\"minecraft:pig\",\"CustomName\":\"x\",\"Sub\":{\"a\":\"b\"}}"},
        {"minecraft:entity_data", "{\"id\":\"minecraft:pig\",\"Health\":5}"},
        {"minecraft:entity_data", "{\"id\":\"minecraft:pig\",\"Flag\":true}"},
        {"minecraft:entity_data", "{\"id\":\"minecraft:pig\",\"Health\":5.5}"},
        {"minecraft:block_entity_data", "{\"id\":\"minecraft:chest\",\"Lock\":\"k\"}"},
        {"minecraft:bucket_entity_data", "{\"a\":\"b\"}"},
        {"minecraft:intangible_projectile", "{}"},
        {"minecraft:waxed", "{}"},
        {"minecraft:can_place_on", "{\"blocks\":\"minecraft:stone\"}"},
        {"minecraft:can_place_on", "[{\"blocks\":[\"minecraft:stone\",\"minecraft:dirt\"]},{\"blocks\":\"#minecraft:logs\",\"state\":{\"axis\":\"y\",\"age\":{\"min\":\"1\",\"max\":\"3\"},\"lit\":{\"min\":\"0\"}}},{\"nbt\":\"{a:1b}\"},{}]"},
        {"minecraft:can_break", "{\"blocks\":\"#minecraft:logs\"}"},
        {"minecraft:can_break", "{\"nbt\":\"{a:1b,b:\\\"x\\\"}\",\"state\":{\"facing\":\"north\"}}"},
        {"minecraft:can_break", "{\"blocks\":\"minecraft:stone\",\"components\":{\"minecraft:damage\":5,\"minecraft:custom_name\":\"Hi\"}}"},
        {"minecraft:compostable", "{\"layers\":1}"},
        {"minecraft:compostable", "{\"layers\":\"minecraft:foo\"}"},
        {"minecraft:cooking_fuel", "{\"burn_time\":200,\"speed_multiplier\":1.5}"},
        {"minecraft:cooking_fuel", "{\"burn_time\":\"minecraft:foo\",\"speed_multiplier\":\"minecraft:bar\"}"},
        {"minecraft:brewing_fuel", "{\"uses\":3,\"speed_multiplier\":2.0}"},
        {"minecraft:mob_visibility", "{\"targeting_entity_types\":\"minecraft:zombie\",\"visibility\":0.5}"},
        {"minecraft:mob_visibility", "{\"targeting_entity_types\":[\"minecraft:zombie\",\"minecraft:husk\"],\"visibility\":0.0}"},
        {"minecraft:pot_decorations", "{\"back\":\"minecraft:brick\",\"left\":{\"id\":\"minecraft:stone\",\"count\":2}}"},
        {"minecraft:pot_decorations", "{}"},
        {"minecraft:block_state", "{\"lit\":\"true\",\"facing\":\"north\"}"},
        {"minecraft:use_remainder", "{\"id\":\"minecraft:bucket\"}"},
        {"minecraft:use_remainder", "{\"id\":\"minecraft:bucket\",\"count\":2}"},
        {"minecraft:sulfur_cube_content", "{\"id\":\"minecraft:stone\"}"},
        {"minecraft:sign_text_front", "{\"messages\":[\"a\",{\"text\":\"b\",\"color\":\"red\"},\"\",{\"text\":\"\"}],\"filtered_messages\":[\"c\",\"d\",\"e\",\"f\"],\"color\":\"red\",\"has_glowing_text\":true}"},
        {"minecraft:sign_text_back", "{\"messages\":[\"\",\"\",\"\",\"\"]}"},
        {"minecraft:sign_text_back", "{\"messages\":[\"x\",\"\",\"\",\"\"],\"color\":\"black\"}"},
        {"minecraft:villager_food", "{\"nutrition\":3}"},
        {"minecraft:ominous_bottle_amplifier", "3"},
        {"minecraft:dye", "\"white\""},
        {"minecraft:dye", "\"orange\""},
        {"minecraft:dye", "\"magenta\""},
        {"minecraft:dye", "\"light_blue\""},
        {"minecraft:dye", "\"yellow\""},
        {"minecraft:dye", "\"lime\""},
        {"minecraft:dye", "\"pink\""},
        {"minecraft:dye", "\"gray\""},
        {"minecraft:dye", "\"light_gray\""},
        {"minecraft:dye", "\"cyan\""},
        {"minecraft:dye", "\"purple\""},
        {"minecraft:dye", "\"blue\""},
        {"minecraft:dye", "\"brown\""},
        {"minecraft:dye", "\"green\""},
        {"minecraft:dye", "\"red\""},
        {"minecraft:dye", "\"black\""},
        {"minecraft:base_color", "\"red\""},
        {"minecraft:wolf/collar", "\"red\""},
        {"minecraft:cat/collar", "\"red\""},
        {"minecraft:sheep/color", "\"red\""},
        {"minecraft:shulker/color", "\"red\""},
        {"minecraft:cushion/color", "\"red\""},
        {"minecraft:tropical_fish/base_color", "\"red\""},
        {"minecraft:tropical_fish/pattern_color", "\"red\""},
        {"minecraft:villager/variant", "\"minecraft:plains\""},
        {"minecraft:villager/variant", "\"minecraft:swamp\""},
        {"minecraft:damage_type", "\"minecraft:cactus\""},
        {"minecraft:block_transformer", "\"minecraft:axe\""},
        {"minecraft:provides_pottery_pattern", "\"minecraft:archer\""},
        {"minecraft:wolf/variant", "\"minecraft:ashen\""},
        {"minecraft:wolf/variant", "\"minecraft:black\""},
        {"minecraft:wolf/sound_variant", "\"minecraft:angry\""},
        {"minecraft:pig/variant", "\"minecraft:cold\""},
        {"minecraft:pig/sound_variant", "\"minecraft:mini\""},
        {"minecraft:frog/variant", "\"minecraft:warm\""},
        {"minecraft:cat/variant", "\"minecraft:calico\""},
        {"minecraft:cat/sound_variant", "\"minecraft:royal\""},
        {"minecraft:cow/variant", "\"minecraft:warm\""},
        {"minecraft:cow/sound_variant", "\"minecraft:moody\""},
        {"minecraft:chicken/variant", "\"minecraft:cold\""},
        {"minecraft:chicken/sound_variant", "\"minecraft:picky\""},
        {"minecraft:zombie_nautilus/variant", "\"minecraft:warm\""},
        {"minecraft:fox/variant", "\"red\""},
        {"minecraft:fox/variant", "\"snow\""},
        {"minecraft:salmon/size", "\"small\""},
        {"minecraft:salmon/size", "\"medium\""},
        {"minecraft:salmon/size", "\"large\""},
        {"minecraft:parrot/variant", "\"red_blue\""},
        {"minecraft:parrot/variant", "\"blue\""},
        {"minecraft:parrot/variant", "\"green\""},
        {"minecraft:parrot/variant", "\"yellow_blue\""},
        {"minecraft:parrot/variant", "\"gray\""},
        {"minecraft:tropical_fish/pattern", "\"kob\""},
        {"minecraft:tropical_fish/pattern", "\"sunstreak\""},
        {"minecraft:tropical_fish/pattern", "\"snooper\""},
        {"minecraft:tropical_fish/pattern", "\"dasher\""},
        {"minecraft:tropical_fish/pattern", "\"brinely\""},
        {"minecraft:tropical_fish/pattern", "\"spotty\""},
        {"minecraft:tropical_fish/pattern", "\"flopper\""},
        {"minecraft:tropical_fish/pattern", "\"stripey\""},
        {"minecraft:tropical_fish/pattern", "\"glitter\""},
        {"minecraft:tropical_fish/pattern", "\"blockfish\""},
        {"minecraft:tropical_fish/pattern", "\"betty\""},
        {"minecraft:tropical_fish/pattern", "\"clayfish\""},
        {"minecraft:mooshroom/variant", "\"red\""},
        {"minecraft:mooshroom/variant", "\"brown\""},
        {"minecraft:rabbit/variant", "\"brown\""},
        {"minecraft:rabbit/variant", "\"white\""},
        {"minecraft:rabbit/variant", "\"black\""},
        {"minecraft:rabbit/variant", "\"white_splotched\""},
        {"minecraft:rabbit/variant", "\"gold\""},
        {"minecraft:rabbit/variant", "\"salt\""},
        {"minecraft:rabbit/variant", "\"evil\""},
        {"minecraft:horse/variant", "\"white\""},
        {"minecraft:horse/variant", "\"creamy\""},
        {"minecraft:horse/variant", "\"chestnut\""},
        {"minecraft:horse/variant", "\"brown\""},
        {"minecraft:horse/variant", "\"black\""},
        {"minecraft:horse/variant", "\"gray\""},
        {"minecraft:horse/variant", "\"dark_brown\""},
        {"minecraft:llama/variant", "\"creamy\""},
        {"minecraft:llama/variant", "\"white\""},
        {"minecraft:llama/variant", "\"brown\""},
        {"minecraft:llama/variant", "\"gray\""},
        {"minecraft:axolotl/variant", "\"lucy\""},
        {"minecraft:axolotl/variant", "\"wild\""},
        {"minecraft:axolotl/variant", "\"gold\""},
        {"minecraft:axolotl/variant", "\"cyan\""},
        {"minecraft:axolotl/variant", "\"blue\""},
        {"minecraft:provides_banner_patterns", "[\"minecraft:stripe_top\",\"minecraft:border\"]"},
        {"minecraft:provides_banner_patterns", "\"minecraft:border\""},
        {"minecraft:repairable", "{\"items\":\"minecraft:stone\"}"},
        {"minecraft:consumable", "{\"on_consume_effects\":[{\"type\":\"minecraft:apply_effects\",\"effects\":[{\"id\":\"minecraft:poison\",\"duration\":1001,\"hidden_effect\":{\"amplifier\":1}}]}]}"},
        {"minecraft:consumable", "{\"on_consume_effects\":[{\"type\":\"minecraft:apply_effects\",\"effects\":[{\"id\":\"minecraft:poison\",\"duration\":1002,\"hidden_effect\":{\"ambient\":true}}]}]}"},
        {"minecraft:consumable", "{\"on_consume_effects\":[{\"type\":\"minecraft:apply_effects\",\"effects\":[{\"id\":\"minecraft:poison\",\"duration\":1003,\"hidden_effect\":{\"show_particles\":false}}]}]}"},
        {"minecraft:consumable", "{\"on_consume_effects\":[{\"type\":\"minecraft:apply_effects\",\"effects\":[{\"id\":\"minecraft:poison\",\"duration\":1004,\"hidden_effect\":{\"duration\":100}}]}]}"},
        {"minecraft:consumable", "{\"on_consume_effects\":[{\"type\":\"minecraft:apply_effects\",\"effects\":[{\"id\":\"minecraft:poison\",\"duration\":1005,\"hidden_effect\":{\"duration\":100,\"amplifier\":1}}]}]}"},
        {"minecraft:consumable", "{\"on_consume_effects\":[{\"type\":\"minecraft:apply_effects\",\"effects\":[{\"id\":\"minecraft:poison\",\"duration\":1006,\"hidden_effect\":{\"hidden_effect\":{\"duration\":5}}}]}]}"},
        {"minecraft:writable_book_content", "{\"pages\":[\"a\",{\"raw\":\"b\",\"filtered\":\"c\"}]}"},
        {"minecraft:writable_book_content", "{}"},
        {"minecraft:written_book_content", "{\"title\":{\"raw\":\"T\",\"filtered\":\"F\"},\"author\":\"A\",\"pages\":[{\"raw\":\"p1\",\"filtered\":\"q1\"},\"p2\"],\"resolved\":true}"},
        {"minecraft:stored_enchantments", "{\"minecraft:mending\":1,\"minecraft:unbreaking\":3}"},
        {"minecraft:charged_projectiles", "[{\"id\":\"minecraft:arrow\"},{\"id\":\"minecraft:firework_rocket\",\"count\":2}]"},
        {"minecraft:container_loot", "{\"loot_table\":\"minecraft:chests/simple_dungeon\",\"seed\":5}"},
        {"minecraft:container_loot", "{\"loot_table\":\"minecraft:chests/simple_dungeon\"}"},
        {"minecraft:custom_data", "\"{a:1,b:\\\"x\\\",d:1b,e:[I;1,2],f:{g:2.5d}}\""},
        {"minecraft:debug_stick_state", "{\"minecraft:oak_stairs\":\"facing\",\"minecraft:lever\":\"powered\"}"},
        {"minecraft:dyed_color", "16711680"},
        {"minecraft:glider", "{}"},
        {"minecraft:unbreakable", "{}"},
        {"minecraft:item_model", "\"minecraft:stick\""},
        {"minecraft:tooltip_style", "\"minecraft:fancy\""},
        {"minecraft:item_name", "\"Name\""},
        {"minecraft:item_name", "{\"text\":\"N\",\"color\":\"red\"}"},
        {"minecraft:lock", "{\"items\":\"minecraft:stick\"}"},
        {"minecraft:lock", "{\"items\":[\"minecraft:stick\",\"minecraft:stone\"],\"count\":{\"min\":1,\"max\":3}}"},
        {"minecraft:lore", "[\"a\",{\"text\":\"b\",\"color\":\"red\"}]"},
        {"minecraft:map_decorations", "{\"x1\":{\"type\":\"minecraft:red_x\",\"x\":1.5,\"z\":-2.0,\"rotation\":90.0}}"},
        {"minecraft:map_id", "7"},
        {"minecraft:max_damage", "100"},
        {"minecraft:max_stack_size", "16"},
        {"minecraft:potion_duration_scale", "0.25"},
        {"minecraft:recipes", "[\"minecraft:stick\",\"minecraft:torch\"]"},
    };

    /** Entry point. */
    public static void run(String[] args) throws Exception {
        Path out = Path.of(args[0]);
        Files.createDirectories(out);
        try (VanillaContext ctx = VanillaContext.load()) {
            var access = ctx.registries().compositeAccess();
            var jsonOps = access.createSerializationContext(JsonOps.INSTANCE);
            var hashOps = access.createSerializationContext(HashOps.CRC32C_INSTANCE);
            var cases = new JsonArray();
            for (String[] c : CASES) {
                DataComponentType<?> type = BuiltInRegistries.DATA_COMPONENT_TYPE.getValue(Identifier.parse(c[0]));
                JsonObject o = new JsonObject();
                o.addProperty("component", c[0]);
                o.addProperty("json", c[1]);
                try {
                    o.addProperty("hash", hash(type, JsonParser.parseString(c[1]), jsonOps, hashOps));
                    o.addProperty("encoded", encoded(type, JsonParser.parseString(c[1]), jsonOps));
                } catch (Throwable t) {
                    o.addProperty("error", String.valueOf(t.getMessage()));
                    DumpUtil.log("FAILED " + c[0] + " " + c[1] + " -> " + t.getMessage());
                }
                cases.add(o);
            }
            Files.writeString(out.resolve("component_hashes.json"), cases.toString());
            DumpUtil.log("wrote " + CASES.length + " component hashes");
        }
    }

    private static <T> String encoded(
            DataComponentType<T> type, JsonElement json, DynamicOps<JsonElement> jsonOps) {
        T value = type.codecOrThrow().parse(jsonOps, json).getOrThrow();
        return type.codecOrThrow().encodeStart(jsonOps, value).getOrThrow().toString();
    }

    private static <T> int hash(
            DataComponentType<T> type,
            JsonElement json,
            DynamicOps<JsonElement> jsonOps,
            DynamicOps<HashCode> hashOps) {
        T value = type.codecOrThrow().parse(jsonOps, json).getOrThrow();
        return type.codecOrThrow().encodeStart(hashOps, value).getOrThrow().asInt();
    }
}
