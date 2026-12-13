package dev.magnetite.oracle.tools;

import com.google.gson.JsonParser;
import com.mojang.serialization.JsonOps;
import dev.magnetite.extractor.VanillaContext;
import java.lang.reflect.Constructor;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.List;
import java.util.Optional;
import net.minecraft.core.Holder;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.component.DataComponentMap;
import net.minecraft.core.component.DataComponentPatch;
import net.minecraft.core.component.DataComponentType;
import net.minecraft.core.component.DataComponents;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.ReloadableServerRegistries;
import net.minecraft.server.ReloadableServerResources;
import net.minecraft.server.dedicated.DedicatedServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.PackRepository;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.CloseableResourceManager;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.util.RandomSource;
import net.minecraft.world.SimpleContainer;
import net.minecraft.world.damagesource.DamageSource;
import net.minecraft.world.damagesource.DamageTypes;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityEquipment;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.EntityTypes;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.monster.zombie.Zombie;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.alchemy.PotionContents;
import net.minecraft.world.item.component.DyedItemColor;
import net.minecraft.world.item.component.InstrumentComponent;
import net.minecraft.world.item.component.ItemAttributeModifiers;
import net.minecraft.world.item.component.OminousBottleAmplifier;
import net.minecraft.world.item.component.SuspiciousStewEffects;
import net.minecraft.world.item.enchantment.Enchantment;
import net.minecraft.world.item.enchantment.ItemEnchantments;
import net.minecraft.world.level.WorldDataConfiguration;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.Property;
import net.minecraft.world.level.dimension.BuiltinDimensionTypes;
import net.minecraft.world.level.levelgen.LegacyRandomSource;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.storage.WorldData;
import net.minecraft.world.level.storage.loot.LootContext;
import net.minecraft.world.level.storage.loot.LootParams;
import net.minecraft.world.level.storage.loot.LootTable;
import net.minecraft.world.level.storage.loot.parameters.LootContextParamSets;
import net.minecraft.world.level.storage.loot.parameters.LootContextParams;
import net.minecraft.world.phys.Vec3;

/** Rolls vanilla loot tables with fixed randoms and dumps the items, for the Rust loot evaluator. */
public final class LootDump {
    private static final String[] CHESTS = {
        "chests/simple_dungeon", "chests/desert_pyramid", "chests/end_city_treasure", "chests/ancient_city",
        "chests/shipwreck_supply", "chests/abandoned_mineshaft", "chests/nether_bridge", "chests/bastion_treasure",
        "chests/stronghold_library", "chests/jungle_temple", "chests/pillager_outpost", "chests/woodland_mansion",
        "chests/village/village_weaponsmith", "chests/ruined_portal", "chests/trial_chambers/reward",
        "chests/trial_chambers/corridor", "chests/igloo_chest", "chests/bastion_other"
    };
    private static final long[] CHEST_SEEDS = {1L, 42L, -123456789L, 987654321987L, 7L, -1L};
    private static final String[] MOBS = {
        "entities/skeleton", "entities/wither_skeleton", "entities/witch", "entities/spider", "entities/blaze",
        "entities/drowned", "entities/creeper", "entities/evoker"
    };
    private static final String[] BLOCKS = {
        "minecraft:diamond_ore", "minecraft:redstone_ore", "minecraft:lapis_ore", "minecraft:gravel",
        "minecraft:oak_leaves", "minecraft:glowstone", "minecraft:wheat[age=7]", "minecraft:melon",
        "minecraft:nether_gold_ore", "minecraft:copper_ore", "minecraft:jungle_leaves", "minecraft:potatoes[age=7]",
        "minecraft:sweet_berry_bush[age=3]", "minecraft:grass_block", "minecraft:short_grass", "minecraft:sea_pickle[pickles=3]",
        "minecraft:cave_vines[berries=true]", "minecraft:amethyst_cluster"
    };
    private static final String[] TOOLS = {"hand", "pick", "pick_fortune1", "pick_fortune3", "pick_silk", "shears", "hoe_fortune2"};
    private static final long[] SEEDS = {3L, 99L, -5000000000L};
    // Inline tables for functions no vanilla table uses, written without spaces so a line keeps them whole.
    private static final String[] TABLES = {
        "{\"pools\":[{\"rolls\":{\"type\":\"minecraft:uniform\",\"min\":1,\"max\":3},\"entries\":["
            + "{\"type\":\"minecraft:item\",\"name\":\"minecraft:stick\",\"modifier\":["
            + "{\"type\":\"minecraft:set_count\",\"count\":{\"type\":\"minecraft:uniform\",\"min\":2,\"max\":5}},"
            + "{\"type\":\"minecraft:set_random_dyes\",\"number_of_dyes\":{\"type\":\"minecraft:add\",\"inputs\":[1,"
            + "{\"type\":\"minecraft:binomial\",\"n\":2,\"p\":0.75}]}},"
            + "{\"type\":\"minecraft:set_random_dyes\",\"number_of_dyes\":{\"type\":\"minecraft:uniform\",\"min\":-1,\"max\":2}},"
            + "{\"type\":\"minecraft:set_count\",\"count\":{\"type\":\"minecraft:uniform\",\"min\":0,\"max\":2},\"add\":true}]},"
            + "{\"type\":\"minecraft:item\",\"name\":\"minecraft:leather_chestplate\",\"modifier\":["
            + "{\"type\":\"minecraft:set_random_dyes\",\"number_of_dyes\":{\"type\":\"minecraft:uniform\",\"min\":1,\"max\":8}}]}]}]}",
        "{\"pools\":[{\"rolls\":3,\"entries\":["
            + "{\"type\":\"minecraft:item\",\"name\":\"minecraft:golden_sword\",\"weight\":3,\"modifier\":["
            + "{\"type\":\"minecraft:set_attributes\",\"replace\":false,\"modifiers\":["
            + "{\"id\":\"minecraft:base_attack_damage\",\"attribute\":\"minecraft:attack_damage\",\"operation\":\"add_value\","
            + "\"amount\":{\"type\":\"minecraft:uniform\",\"min\":1.0,\"max\":7.5},\"slot\":\"mainhand\"},"
            + "{\"id\":\"minecraft:oracle_speed\",\"attribute\":\"minecraft:movement_speed\",\"operation\":\"add_multiplied_total\","
            + "\"amount\":{\"type\":\"minecraft:uniform\",\"min\":-0.5,\"max\":0.5},\"slot\":[\"head\",\"chest\",\"legs\",\"feet\",\"any\"]}]}]},"
            + "{\"type\":\"minecraft:item\",\"name\":\"minecraft:iron_helmet\",\"weight\":2,\"modifier\":["
            + "{\"type\":\"minecraft:set_count\",\"count\":{\"type\":\"minecraft:uniform\",\"min\":1,\"max\":3}},"
            + "{\"type\":\"minecraft:set_attributes\",\"modifiers\":["
            + "{\"id\":\"minecraft:oracle_a\",\"attribute\":\"minecraft:armor\",\"operation\":\"add_value\","
            + "\"amount\":{\"type\":\"minecraft:uniform\",\"min\":0.0,\"max\":4.0},\"slot\":[\"head\",\"armor\"]},"
            + "{\"id\":\"minecraft:oracle_b\",\"attribute\":\"minecraft:luck\",\"operation\":\"add_value\","
            + "\"amount\":{\"type\":\"minecraft:uniform\",\"min\":-1.0,\"max\":1.0},\"slot\":[\"mainhand\",\"offhand\",\"hand\"]},"
            + "{\"id\":\"minecraft:oracle_a\",\"attribute\":\"minecraft:armor\",\"operation\":\"add_multiplied_base\","
            + "\"amount\":2.5,\"slot\":\"armor\"}]},"
            + "{\"type\":\"minecraft:set_count\",\"count\":{\"type\":\"minecraft:uniform\",\"min\":1,\"max\":2},\"add\":true}]}]}]}"
    };

    private static ServerLevel level;
    private static HolderLookup.Provider lookup;

    private LootDump() {}

    /** Entry point. */
    public static void run(String[] args) throws Exception {
        StringBuilder sb = new StringBuilder();
        try (VanillaContext ctx = VanillaContext.load()) {
            PackRepository packs = ServerPacksSource.createVanillaTrustedRepository();
            MinecraftServer.configurePackRepository(packs, WorldDataConfiguration.DEFAULT, true, false);
            CloseableResourceManager resources = new MultiPackResourceManager(PackType.SERVER_DATA, packs.openAllSelected());
            ReloadableServerRegistries.LoadResult loaded =
                ReloadableServerRegistries.reload(ctx.registries(), List.of(), resources, Runnable::run).join();
            lookup = loaded.lookupWithUpdatedTags();
            setupLevel(loaded, resources);
            chests(sb);
            mobs(sb);
            blocks(sb);
            inline(sb);
            resources.close();
        }
        DumpUtil.write("loot.txt", sb);
    }

    private static void setupLevel(ReloadableServerRegistries.LoadResult loaded, CloseableResourceManager resources) throws Exception {
        level = DumpUtil.alloc(ServerLevel.class);
        DumpUtil.set(level, "registryAccess", loaded.layers().compositeAccess());
        DumpUtil.set(level, "dimensionTypeRegistration", loaded.layers().compositeAccess().lookupOrThrow(Registries.DIMENSION_TYPE)
            .getOrThrow(BuiltinDimensionTypes.OVERWORLD));
        MinecraftServer server = DumpUtil.alloc(DedicatedServer.class);
        ReloadableServerResources managers = DumpUtil.alloc(ReloadableServerResources.class);
        DumpUtil.set(managers, "fullRegistryHolder", new ReloadableServerRegistries.Holder(lookup));
        Class<?> rr = Class.forName("net.minecraft.server.MinecraftServer$ReloadableResources");
        Constructor<?> make = rr.getDeclaredConstructors()[0];
        make.setAccessible(true);
        DumpUtil.set(server, "resources", make.newInstance(resources, managers));
        DumpUtil.set(server, "worldData", Proxy.newProxyInstance(LootDump.class.getClassLoader(),
            new Class<?>[] {WorldData.class}, (px, m, ar) -> {
                if (m.getName().equals("enabledFeatures")) {
                    return FeatureFlags.VANILLA_SET;
                }
                throw new UnsupportedOperationException("worldData." + m.getName());
            }));
        DumpUtil.set(level, "server", server);
    }

    private static LootTable table(String path) {
        ResourceKey<LootTable> key = ResourceKey.create(Registries.LOOT_TABLE, Identifier.withDefaultNamespace(path));
        return lookup.lookupOrThrow(Registries.LOOT_TABLE).getOrThrow(key).value();
    }

    /** Chest tables filled with a seed, with the origin below the world so biome checks fail. */
    private static void chests(StringBuilder sb) {
        for (String t : CHESTS) {
            for (long seed : CHEST_SEEDS) {
                LootParams params = new LootParams.Builder(level).withParameter(LootContextParams.ORIGIN, new Vec3(0, -10000, 0))
                    .create(LootContextParamSets.CHEST);
                List<String> items = new ArrayList<>();
                table(t).getRandomItems(params, seed).forEach(s -> items.add(item(s)));
                sb.append("items ").append(t).append(' ').append(seed).append(' ').append(String.join("|", items)).append('\n');
                SimpleContainer box = new SimpleContainer(27);
                table(t).fill(box, params, seed);
                List<String> slots = new ArrayList<>();
                for (int i = 0; i < box.getContainerSize(); i++) {
                    if (!box.getItem(i).isEmpty()) {
                        slots.add(i + ":" + item(box.getItem(i)));
                    }
                }
                sb.append("fill ").append(t).append(' ').append(seed).append(' ').append(String.join("|", slots)).append('\n');
            }
        }
    }

    private static Holder<Enchantment> ench(String name) {
        return lookup.lookupOrThrow(Registries.ENCHANTMENT)
            .getOrThrow(ResourceKey.create(Registries.ENCHANTMENT, Identifier.withDefaultNamespace(name)));
    }

    // An entity shell with only its type and equipment, enough for the loot functions used here.
    private static <T extends LivingEntity> T entity(Class<T> c, EntityType<?> type, ItemStack mainHand) throws Exception {
        T e = DumpUtil.alloc(c);
        DumpUtil.set(e, "type", type);
        EntityEquipment equipment = new EntityEquipment();
        equipment.set(EquipmentSlot.MAINHAND, mainHand);
        DumpUtil.set(e, "equipment", equipment);
        return e;
    }

    // Mob drops killed by a player holding a sword with looting, with the xoroshiro random of a sequence.
    private static void mobs(StringBuilder sb) throws Exception {
        for (String t : MOBS) {
            String name = t.substring(t.indexOf('/') + 1);
            EntityType<?> type = BuiltInRegistries.ENTITY_TYPE.getValue(Identifier.withDefaultNamespace(name));
            for (int looting : new int[] {0, 1, 3}) {
                for (boolean byPlayer : new boolean[] {true, false}) {
                    for (long seed : SEEDS) {
                        ItemStack sword = new ItemStack(BuiltInRegistries.ITEM.getValue(Identifier.withDefaultNamespace("diamond_sword")));
                        if (looting > 0) {
                            sword.enchant(ench("looting"), looting);
                        }
                        ServerPlayer killer = entity(ServerPlayer.class, EntityTypes.PLAYER, sword);
                        Entity victim = entity(Zombie.class, type, ItemStack.EMPTY);
                        DamageSource src = new DamageSource(
                            lookup.lookupOrThrow(Registries.DAMAGE_TYPE).getOrThrow(DamageTypes.PLAYER_ATTACK), killer);
                        LootParams.Builder b = new LootParams.Builder(level)
                            .withParameter(LootContextParams.THIS_ENTITY, victim)
                            .withParameter(LootContextParams.ORIGIN, Vec3.ZERO)
                            .withParameter(LootContextParams.DAMAGE_SOURCE, src)
                            .withParameter(LootContextParams.ATTACKING_ENTITY, killer)
                            .withParameter(LootContextParams.DIRECT_ATTACKING_ENTITY, killer);
                        if (byPlayer) {
                            b = b.withParameter(LootContextParams.LAST_DAMAGE_PLAYER, killer);
                        }
                        LootParams params = b.create(LootContextParamSets.ENTITY);
                        sb.append("mob ").append(t).append(' ').append(looting).append(' ').append(byPlayer ? 1 : 0)
                            .append(' ').append(seed).append(' ')
                            .append(roll(t, params, new XoroshiroRandomSource(seed))).append('\n');
                    }
                }
            }
        }
    }

    private static ItemStack tool(String spec) {
        String item = switch (spec) {
            case "hand" -> null;
            case "shears" -> "shears";
            case "hoe_fortune2" -> "diamond_hoe";
            default -> "diamond_pickaxe";
        };
        if (item == null) {
            return ItemStack.EMPTY;
        }
        ItemStack s = new ItemStack(BuiltInRegistries.ITEM.getValue(Identifier.withDefaultNamespace(item)));
        switch (spec) {
            case "pick_fortune1" -> s.enchant(ench("fortune"), 1);
            case "pick_fortune3" -> s.enchant(ench("fortune"), 3);
            case "hoe_fortune2" -> s.enchant(ench("fortune"), 2);
            case "pick_silk" -> s.enchant(ench("silk_touch"), 1);
            default -> { }
        }
        return s;
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    private static BlockState state(String spec) {
        int open = spec.indexOf('[');
        String id = open < 0 ? spec : spec.substring(0, open);
        Block block = BuiltInRegistries.BLOCK.getValue(Identifier.parse(id));
        BlockState st = block.defaultBlockState();
        if (open >= 0) {
            for (String kv : spec.substring(open + 1, spec.length() - 1).split(",")) {
                String[] p = kv.split("=");
                Property prop = block.getStateDefinition().getProperty(p[0]);
                st = st.setValue(prop, (Comparable) prop.getValue(p[1]).orElseThrow());
            }
        }
        return st;
    }

    // Block drops with several tools, with and without an explosion, legacy and xoroshiro randoms.
    private static void blocks(StringBuilder sb) {
        for (String spec : BLOCKS) {
            BlockState st = state(spec);
            String path = st.getBlock().getLootTable().orElseThrow().identifier().getPath();
            for (String tool : TOOLS) {
                for (float radius : new float[] {0f, 4f}) {
                    for (long seed : SEEDS) {
                        for (String algo : new String[] {"legacy", "xoro"}) {
                            LootParams.Builder b = new LootParams.Builder(level)
                                .withParameter(LootContextParams.BLOCK_STATE, st)
                                .withParameter(LootContextParams.ORIGIN, Vec3.ZERO)
                                .withParameter(LootContextParams.TOOL, tool(tool));
                            if (radius > 0) {
                                b = b.withParameter(LootContextParams.EXPLOSION_RADIUS, radius);
                            }
                            LootParams params = b.create(LootContextParamSets.BLOCK);
                            RandomSource r = algo.equals("legacy") ? new LegacyRandomSource(seed) : new XoroshiroRandomSource(seed);
                            sb.append("block ").append(spec).append(' ').append(path).append(' ').append(tool).append(' ')
                                .append((int) radius).append(' ').append(algo).append(' ').append(seed).append(' ')
                                .append(roll(path, params, r)).append('\n');
                        }
                    }
                }
            }
        }
    }

    // Inline tables rolled with both random kinds, the table text goes into the line.
    private static void inline(StringBuilder sb) {
        for (String json : TABLES) {
            LootTable t = LootTable.DIRECT_CODEC
                .parse(lookup.createSerializationContext(JsonOps.INSTANCE), JsonParser.parseString(json)).getOrThrow();
            for (long seed : SEEDS) {
                for (String algo : new String[] {"legacy", "xoro"}) {
                    LootParams params = new LootParams.Builder(level).create(LootContextParamSets.EMPTY);
                    RandomSource r = algo.equals("legacy") ? new LegacyRandomSource(seed) : new XoroshiroRandomSource(seed);
                    LootContext context = new LootContext.Builder(params).withOptionalRandomSource(r).create(Optional.empty());
                    List<String> items = new ArrayList<>();
                    t.getRandomItems(context, s -> items.add(item(s)));
                    sb.append("table ").append(algo).append(' ').append(seed).append(' ').append(json).append(' ')
                        .append(items.isEmpty() ? "-" : String.join("|", items)).append('\n');
                }
            }
        }
    }

    private static String roll(String path, LootParams params, RandomSource random) {
        LootTable t = table(path);
        LootContext context = new LootContext.Builder(params).withOptionalRandomSource(random).create(Optional.empty());
        List<String> items = new ArrayList<>();
        t.getRandomItems(context, s -> items.add(item(s)));
        return items.isEmpty() ? "-" : String.join("|", items);
    }

    private static <T> T patched(DataComponentPatch patch, DataComponentType<T> type) {
        return patch.get(DataComponentMap.EMPTY, type);
    }

    private static String enchants(ItemEnchantments e) {
        List<String> out = new ArrayList<>();
        for (var entry : e.entrySet()) {
            out.add(entry.getKey().getRegisteredName() + "=" + entry.getIntValue());
        }
        out.sort(null);
        return String.join("+", out);
    }

    // Item id, count and the changed components the loot functions set.
    private static String item(ItemStack s) {
        StringBuilder b = new StringBuilder();
        b.append(BuiltInRegistries.ITEM.getKey(s.getItem())).append('*').append(s.getCount());
        DataComponentPatch patch = s.getComponentsPatch();
        List<String> parts = new ArrayList<>();
        ItemEnchantments e = patched(patch, DataComponents.ENCHANTMENTS);
        if (e != null && !e.isEmpty()) {
            parts.add("ench=" + enchants(e));
        }
        ItemEnchantments stored = patched(patch, DataComponents.STORED_ENCHANTMENTS);
        if (stored != null && !stored.isEmpty()) {
            parts.add("stored=" + enchants(stored));
        }
        Integer damage = patched(patch, DataComponents.DAMAGE);
        if (damage != null && damage != 0) {
            parts.add("damage=" + damage);
        }
        PotionContents potion = patched(patch, DataComponents.POTION_CONTENTS);
        if (potion != null && potion.potion().isPresent()) {
            parts.add("potion=" + potion.potion().get().getRegisteredName());
        }
        SuspiciousStewEffects stew = patched(patch, DataComponents.SUSPICIOUS_STEW_EFFECTS);
        if (stew != null) {
            List<String> fx = new ArrayList<>();
            for (SuspiciousStewEffects.Entry x : stew.effects()) {
                fx.add(x.effect().getRegisteredName() + "=" + x.duration());
            }
            parts.add("stew=" + String.join("+", fx));
        }
        InstrumentComponent horn = patched(patch, DataComponents.INSTRUMENT);
        if (horn != null) {
            parts.add("instrument=" + horn.instrument().getRegisteredName());
        }
        OminousBottleAmplifier amp = patched(patch, DataComponents.OMINOUS_BOTTLE_AMPLIFIER);
        if (amp != null) {
            parts.add("ominous=" + amp.value());
        }
        DyedItemColor dye = patched(patch, DataComponents.DYED_COLOR);
        if (dye != null) {
            parts.add("dye=" + dye.rgb());
        }
        ItemAttributeModifiers attrs = patched(patch, DataComponents.ATTRIBUTE_MODIFIERS);
        if (attrs != null) {
            List<String> mods = new ArrayList<>();
            for (ItemAttributeModifiers.Entry m : attrs.modifiers()) {
                mods.add(m.attribute().getRegisteredName() + "/" + m.modifier().id() + "/"
                    + Long.toHexString(Double.doubleToRawLongBits(m.modifier().amount())) + "/"
                    + m.modifier().operation().getSerializedName() + "/" + m.slot().getSerializedName());
            }
            parts.add("attr=" + String.join("+", mods));
        }
        if (!parts.isEmpty()) {
            b.append('{').append(String.join(",", parts)).append('}');
        }
        return b.toString();
    }
}
