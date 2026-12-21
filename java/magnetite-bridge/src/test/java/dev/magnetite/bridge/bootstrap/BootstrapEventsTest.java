package dev.magnetite.bridge.bootstrap;

import static java.lang.foreign.ValueLayout.JAVA_BYTE;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.NativeTable;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.lifecycle.Lifecycle;
import dev.magnetite.bridge.lifecycle.LifecycleManager;
import dev.magnetite.bridge.nbt.JsonNbt;
import dev.magnetite.bridge.nbt.Nbt;
import io.papermc.paper.datapack.DatapackManager;
import io.papermc.paper.datapack.DatapackRegistrar;
import io.papermc.paper.datapack.DatapackSource;
import io.papermc.paper.datapack.DiscoveredDatapack;
import io.papermc.paper.dialog.Dialog;
import io.papermc.paper.plugin.bootstrap.BootstrapContext;
import io.papermc.paper.plugin.configuration.PluginMeta;
import io.papermc.paper.plugin.lifecycle.event.registrar.ReloadableRegistrarEvent.Cause;
import io.papermc.paper.plugin.lifecycle.event.types.LifecycleEvents;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.data.EnchantmentRegistryEntry;
import io.papermc.paper.registry.data.client.ClientTextureAsset;
import io.papermc.paper.registry.data.dialog.DialogBase;
import io.papermc.paper.registry.event.RegistryEvents;
import io.papermc.paper.registry.keys.EnchantmentKeys;
import io.papermc.paper.registry.tag.Tag;
import io.papermc.paper.registry.tag.TagKey;
import io.papermc.paper.tag.TagEntry;
import java.io.IOException;
import java.lang.foreign.MemorySegment;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.lang.reflect.Constructor;
import java.lang.reflect.Field;
import java.lang.reflect.Proxy;
import java.net.URI;
import java.nio.file.FileSystem;
import java.nio.file.FileSystems;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import org.bukkit.GameEvent;
import org.bukkit.MusicInstrument;
import org.bukkit.Sound;
import org.bukkit.damage.DamageScaling;
import org.bukkit.enchantments.Enchantment;
import org.bukkit.inventory.EquipmentSlotGroup;
import org.junit.jupiter.api.AfterAll;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

/** Runs the registry, tag and data pack events against a host that keeps what it is told. */
@SuppressWarnings({"restricted", "unchecked"})
class BootstrapEventsTest {

    private static final String SHARPNESS = """
            {"anvil_cost":1,"description":{"translate":"enchantment.minecraft.sharpness"},"effects":{"a":[]},
            "exclusive_set":"#minecraft:exclusive_set/damage","max_cost":{"base":21,"per_level_above_first":11},
            "max_level":5,"min_cost":{"base":1,"per_level_above_first":11},"slots":["mainhand"],
            "supported_items":"#minecraft:enchantable/sharp_weapon","weight":10}""";

    private static final String LINKS = """
            {"type":"minecraft:server_links","title":"Links","columns":1,"button_width":310}""";

    private static final Map<String, Map<String, String>> ENTRIES = new LinkedHashMap<>();
    private static final List<String> TOLD = new ArrayList<>();

    private static Object previous;
    private static Field current;

    private final List<Object> seen = new ArrayList<>();
    private final BootstrapContext shop = context();

    @BeforeAll
    static void install() throws Exception {
        current = NativeTable.class.getDeclaredField("current");
        current.setAccessible(true);
        previous = current.get(null);
        MethodHandle host = MethodHandles.lookup().findStatic(BootstrapEventsTest.class, "host",
                MethodType.methodType(int.class, int.class, int.class, MemorySegment.class, int.class,
                        MemorySegment.class, int.class));
        MethodHandle[] downcalls = new MethodHandle[NativeTable.Slot.values().length];
        downcalls[NativeTable.Slot.HOST_CALL.index()] = host;
        Constructor<?> make = null;
        for (Constructor<?> c : NativeTable.class.getDeclaredConstructors()) {
            if (c.getParameterCount() == 4) {
                make = c;
            }
        }
        make.setAccessible(true);
        current.set(null, make.newInstance(MemorySegment.NULL, 5, downcalls, null));
    }

    @AfterAll
    static void restore() throws Exception {
        current.set(null, previous);
    }

    @AfterEach
    void forget() {
        Lifecycle.unregisterAll(BootstrapContext.class);
        ENTRIES.clear();
        TOLD.clear();
    }

    // The fake host call.
    static int host(int op, int world, MemorySegment in, int length, MemorySegment out, int capacity) {
        Wire.Reader r = new Wire.Reader(in.reinterpret(Math.max(length, 1)).asSlice(0, length).toArray(JAVA_BYTE));
        int ask = op == HostCall.SERVER ? r.i32() : -1;
        if (ask != 28 && ask != 17) {
            return -1;
        }
        Wire.Writer w = new Wire.Writer();
        switch (ask == 17 ? ask : r.i32()) {
            case 17 -> w.text(ENTRIES.getOrDefault("minecraft:" + r.text(), Map.of()).getOrDefault(r.text(), ""));
            case 0 -> {
                Map<String, String> all = ENTRIES.getOrDefault(r.text(), Map.of());
                w.i32(all.size());
                all.forEach((key, json) -> w.text(key).text(json));
            }
            case 1 -> {
                String registry = r.text();
                String key = r.text();
                ENTRIES.computeIfAbsent(registry, k -> new LinkedHashMap<>())
                        .put(key, r.i32() == 0 ? r.text() : JsonNbt.back(Nbt.decode(r.bytes())).toString());
                w.text("");
            }
            case 3 -> {
                r.text();
                w.i32(2).text("minecraft:loud").i32(1).text("minecraft:call").i32(2);
                w.text("minecraft:all").i32(2).text("minecraft:loud").i32(3).text("minecraft:sing").i32(2);
            }
            case 4 -> {
                int count = r.i32();
                for (int i = 0; i < count; i++) {
                    StringBuilder line = new StringBuilder(r.text() + " " + r.text());
                    int ids = r.i32();
                    for (int id = 0; id < ids; id++) {
                        line.append(' ').append(r.text());
                    }
                    TOLD.add(line.toString());
                }
                TOLD.add("tags " + count);
            }
            case 5 -> TOLD.add("clear");
            case 6 -> {
                StringBuilder line = new StringBuilder(r.text() + " " + r.text() + " " + r.i32() + " " + r.i32());
                r.bytes();
                int files = r.i32();
                for (int i = 0; i < files; i++) {
                    line.append(' ').append(r.text()).append('=').append(new String(r.bytes()));
                }
                TOLD.add(line.toString());
                w.i32(2);
            }
            case 7 -> TOLD.add("remove " + r.text());
            case 8 -> TOLD.add("use");
            default -> {
                return -1;
            }
        }
        byte[] answer = w.toBytes();
        if (answer.length > capacity) {
            return answer.length;
        }
        MemorySegment.copy(answer, 0, out.reinterpret(capacity), JAVA_BYTE, 0, answer.length);
        return answer.length;
    }

    private static BootstrapContext context() {
        PluginMeta meta = (PluginMeta) Proxy.newProxyInstance(BootstrapEventsTest.class.getClassLoader(),
                new Class<?>[] {PluginMeta.class}, (proxy, method, args) -> "Shop");
        LifecycleManager<?>[] manager = new LifecycleManager<?>[1];
        BootstrapContext context = (BootstrapContext) Proxy.newProxyInstance(
                BootstrapEventsTest.class.getClassLoader(), new Class<?>[] {BootstrapContext.class},
                (proxy, method, args) -> switch (method.getName()) {
                    case "getPluginMeta" -> meta;
                    case "getLifecycleManager" -> manager[0];
                    case "hashCode" -> 1;
                    case "equals" -> proxy == args[0];
                    default -> "Shop";
                });
        manager[0] = new LifecycleManager<>(context, () -> true);
        return context;
    }

    private String failure(Runnable action) {
        try {
            action.run();
            return "nothing";
        } catch (RuntimeException e) {
            return e.getClass().getSimpleName() + " " + e.getMessage();
        }
    }

    private static JsonObject entry(RegistryKey<?> registry, String key) {
        String json = ENTRIES.getOrDefault(registry.key().asString(), Map.of()).get(key);
        return json == null ? null : JsonParser.parseString(json).getAsJsonObject();
    }

    private static void fill(EnchantmentRegistryEntry.Builder b) {
        b.description(Component.text("Heavy")).weight(3).maxLevel(4).anvilCost(2)
                .minimumCost(EnchantmentRegistryEntry.EnchantmentCost.of(1, 2))
                .maximumCost(EnchantmentRegistryEntry.EnchantmentCost.of(5, 6))
                .activeSlots(EquipmentSlotGroup.MAINHAND, EquipmentSlotGroup.ARMOR);
    }

    @Test
    void bootstrappersChangeAndAddEnchantments() {
        ENTRIES.put("minecraft:enchantment", new LinkedHashMap<>(Map.of("minecraft:sharpness", SHARPNESS)));
        TypedKey<Enchantment> heavy = TypedKey.create(RegistryKey.ENCHANTMENT, "shop:heavy");
        var events = shop.getLifecycleManager();
        events.registerEventHandler(RegistryEvents.entryAdd(RegistryKey.ENCHANTMENT).newHandler(event -> {
            seen.add(event.builder().maxLevel());
            seen.add(event.builder().exclusiveWith() instanceof Tag<?> tag
                    ? tag.tagKey().key().asString() : "no tag");
            seen.add(event.builder().minimumCost().additionalPerLevelCost());
            event.builder().maxLevel(9);
        }).filter(EnchantmentKeys.SHARPNESS::equals));
        events.registerEventHandler(RegistryEvents.compose(RegistryKey.ENCHANTMENT), event -> {
            var registry = event.registry();
            registry.register(heavy, b -> {
                fill(b);
                b.supportedItems(event.getOrCreateTag(TagKey.create(RegistryKey.ITEM, "minecraft:swords")));
            });
            seen.add(failure(() -> registry.register(heavy, b -> { })));
            TypedKey<Enchantment> half = TypedKey.create(RegistryKey.ENCHANTMENT, "shop:half");
            seen.add(failure(() -> registry.register(half, BootstrapEventsTest::fill)));
            seen.add(failure(() -> registry.register(half, b -> b.weight(0))));
            registry.registerWith(TypedKey.create(RegistryKey.ENCHANTMENT, "shop:sharper"),
                    made -> made.copyFrom(EnchantmentKeys.SHARPNESS).weight(1));
        });
        RegistryRound.round();

        assertEquals(List.of(5, "minecraft:exclusive_set/damage", 11), seen.subList(0, 3));
        assertEquals("IllegalStateException Adding duplicate key 'shop:heavy' to registry", seen.get(3));
        assertEquals("IllegalStateException supportedItems has not been configured", seen.get(4));
        assertTrue(seen.get(5).toString().startsWith("IllegalArgumentException argument weight must be in"));
        JsonObject sharpness = entry(RegistryKey.ENCHANTMENT, "minecraft:sharpness");
        assertEquals(9, sharpness.get("max_level").getAsInt());
        assertTrue(sharpness.has("effects"), "fields the API does not know stay");
        JsonObject made = entry(RegistryKey.ENCHANTMENT, "shop:heavy");
        assertEquals("#minecraft:swords", made.get("supported_items").getAsString());
        assertEquals("[\"mainhand\",\"armor\"]", made.get("slots").toString());
        assertEquals("{\"base\":5,\"per_level_above_first\":6}", made.get("max_cost").toString());
        assertNull(entry(RegistryKey.ENCHANTMENT, "shop:half"));
        JsonObject sharper = entry(RegistryKey.ENCHANTMENT, "shop:sharper");
        assertEquals(9, sharper.get("max_level").getAsInt(), "a copy starts from the changed entry");
        assertTrue(sharper.has("effects"));
    }

    @Test
    @SuppressWarnings("removal")
    void bootstrappersChangeAndAddGameEvents() {
        ENTRIES.put("minecraft:game_event",
                new LinkedHashMap<>(Map.of("minecraft:step", "{\"notification_radius\":16}")));
        var events = shop.getLifecycleManager();
        events.registerEventHandler(RegistryEvents.GAME_EVENT.entryAdd(), event -> {
            seen.add(event.builder().range());
            event.builder().range(event.builder().range() * 2);
        });
        events.registerEventHandler(RegistryEvents.GAME_EVENT.compose(), event -> {
            TypedKey<GameEvent> boom = TypedKey.create(RegistryKey.GAME_EVENT, "shop:boom");
            seen.add(failure(() -> event.registry().register(boom, b -> b.range(-1))));
            event.registry().register(boom, b -> b.range(20));
        });
        RegistryRound.round();

        assertEquals(16, seen.get(0));
        assertTrue(seen.get(1).toString().startsWith("IllegalArgumentException"));
        assertEquals(20, seen.get(2), "handlers of the add event see new events too");
        assertEquals("{\"notification_radius\":32}", entry(RegistryKey.GAME_EVENT, "minecraft:step").toString());
        assertEquals("{\"notification_radius\":40}", entry(RegistryKey.GAME_EVENT, "shop:boom").toString());
    }

    @Test
    void bootstrappersAddSoundsVariantsAndDamage() {
        var events = shop.getLifecycleManager();
        events.registerEventHandler(RegistryEvents.compose(RegistryKey.JUKEBOX_SONG), event -> event.registry()
                .register(TypedKey.create(RegistryKey.JUKEBOX_SONG, "shop:tune"), b -> {
                    b.soundEvent(made -> made.empty().location(Key.key("shop:tune")).fixedRange(8f))
                            .description(Component.text("Tune")).lengthInSeconds(12.5f).comparatorOutput(4);
                    seen.add(b.soundEvent().entry().location().asString());
                }));
        events.registerEventHandler(RegistryEvents.compose(RegistryKey.DAMAGE_TYPE), event -> event.registry()
                .register(TypedKey.create(RegistryKey.DAMAGE_TYPE, "shop:debt"), b -> {
                    b.messageId("debt").exhaustion(0.5f).damageScaling(DamageScaling.NEVER);
                    seen.add(b.deathMessageType().name());
                }));
        events.registerEventHandler(RegistryEvents.compose(RegistryKey.WOLF_VARIANT), event -> event.registry()
                .register(TypedKey.create(RegistryKey.WOLF_VARIANT, "shop:guard"), b -> {
                    var skin = ClientTextureAsset.clientTextureAsset("shop:guard");
                    b.angryClientTextureAsset(skin).wildClientTextureAsset(skin).tameClientTextureAsset(skin)
                            .babyAngryClientTextureAsset(skin).babyWildClientTextureAsset(skin)
                            .babyTameClientTextureAsset(skin);
                }));
        TypedKey<Sound> moo = TypedKey.create(RegistryKey.SOUND_EVENT, "minecraft:entity.cow.ambient");
        events.registerEventHandler(RegistryEvents.compose(RegistryKey.COW_SOUND_VARIANT), event -> event.registry()
                .register(TypedKey.create(RegistryKey.COW_SOUND_VARIANT, "shop:calm"),
                        b -> b.ambientSound(moo).hurtSound(moo).deathSound(moo).stepSound(moo)));
        RegistryRound.round();

        assertEquals(List.of("DEFAULT", "shop:tune"), seen);
        JsonObject tune = entry(RegistryKey.JUKEBOX_SONG, "shop:tune");
        assertEquals("{\"sound_id\":\"shop:tune\",\"range\":8.0}", tune.get("sound_event").toString());
        assertEquals("never", entry(RegistryKey.DAMAGE_TYPE, "shop:debt").get("scaling").getAsString());
        assertEquals("minecraft:entity.cow.ambient",
                entry(RegistryKey.COW_SOUND_VARIANT, "shop:calm").get("step_sound").getAsString());
        JsonObject guard = entry(RegistryKey.WOLF_VARIANT, "shop:guard");
        assertEquals("shop:guard", guard.getAsJsonObject("baby_assets").get("tame").getAsString());
        assertEquals(0, guard.getAsJsonArray("spawn_conditions").size(), "it never spawns on its own");
    }

    @Test
    void bootstrappersChangeAndCopyDialogs() {
        ENTRIES.put("minecraft:dialog", new LinkedHashMap<>(Map.of("minecraft:links", LINKS, "minecraft:other", LINKS)));
        TypedKey<Dialog> links = TypedKey.create(RegistryKey.DIALOG, "minecraft:links");
        var events = shop.getLifecycleManager();
        events.registerEventHandler(RegistryEvents.entryAdd(RegistryKey.DIALOG).newHandler(event -> {
            seen.add(event.key().key().asString() + " " + event.builder().base().title());
            event.builder().base(DialogBase.builder(Component.text("Changed")).build());
        }).filter(key -> !key.key().value().equals("other")));
        events.registerEventHandler(RegistryEvents.compose(RegistryKey.DIALOG), event -> {
            event.registry().registerWith(TypedKey.create(RegistryKey.DIALOG, "shop:copy"),
                    made -> made.copyFrom(links));
            seen.add(failure(() -> event.registry().registerWith(links, made -> made.empty())));
            seen.add(failure(() -> event.registry().registerWith(TypedKey.create(RegistryKey.DIALOG, "shop:lost"),
                    made -> made.copyFrom(TypedKey.create(RegistryKey.DIALOG, "shop:nothing")))));
        });
        RegistryRound.round();

        assertEquals("minecraft:links " + Component.text("Links"), seen.getFirst());
        assertEquals("IllegalStateException Adding duplicate key 'minecraft:links' to registry", seen.get(2));
        assertTrue(seen.get(3).toString().startsWith("IllegalArgumentException"), seen.get(3).toString());
        assertEquals("Changed", entry(RegistryKey.DIALOG, "minecraft:links").get("title").getAsString());
        assertEquals(LINKS, ENTRIES.get("minecraft:dialog").get("minecraft:other"), "nobody changed it");
        JsonObject copy = entry(RegistryKey.DIALOG, "shop:copy");
        assertEquals("minecraft:server_links", copy.get("type").getAsString());
        assertEquals(310, copy.get("button_width").getAsInt());
    }

    @Test
    void bootstrappersFillTags() {
        RegistryKey<MusicInstrument> registry = RegistryKey.INSTRUMENT;
        TagKey<MusicInstrument> loud = TagKey.create(registry, "minecraft:loud");
        var events = shop.getLifecycleManager();
        events.registerEventHandler(LifecycleEvents.TAGS.preFlatten(registry), event -> {
            seen.add(event.cause());
            seen.add(event.registrar().getTag(TagKey.create(registry, "minecraft:all")).getFirst().isTag());
            event.registrar().addToTag(loud, Set.of(TagEntry.valueEntry(TypedKey.create(registry, "shop:horn"))));
            event.registrar().setTag(TagKey.create(registry, "shop:broken"),
                    Set.of(TagEntry.tagEntry(TagKey.create(registry, "shop:nothing"))));
        });
        events.registerEventHandler(LifecycleEvents.TAGS.postFlatten(registry), event -> {
            seen.add(event.registrar().getTag(TagKey.create(registry, "minecraft:all")).size());
            seen.add(event.registrar().hasTag(TagKey.create(registry, "shop:broken")));
            seen.add(failure(() -> event.registrar().getTag(TagKey.create(registry, "shop:broken"))));
            event.registrar().setTag(TagKey.create(registry, "shop:mine"),
                    Set.of(TypedKey.create(registry, "shop:horn")));
        });
        TagRound.runAll(Cause.INITIAL);

        assertEquals(List.of(Cause.INITIAL, true, 3, false, "NoSuchElementException Tag shop:broken is not present"),
                seen);
        String at = "minecraft:instrument ";
        assertEquals(List.of(at + "minecraft:loud minecraft:call shop:horn",
                at + "minecraft:all minecraft:call shop:horn minecraft:sing", at + "shop:mine shop:horn", "tags 3"),
                TOLD);
        TOLD.clear();
        Lifecycle.unregisterAll(BootstrapContext.class);
        TagRound.runAll(Cause.RELOAD);
        assertEquals(List.of("tags 0"), TOLD, "the tags go with the plugin");
        TagRound.runAll(Cause.RELOAD);
        assertEquals(1, TOLD.size());
    }

    private static void pack(Path root) throws Exception {
        Files.createDirectories(root.resolve("data/shop/function"));
        Files.writeString(root.resolve("pack.mcmeta"), "{\"pack\":{\"description\":\"Goods\",\"pack_format\":1}}");
        Files.writeString(root.resolve("data/shop/function/a.mcfunction"), "say hi");
        Files.writeString(root.resolve("data/shop/notes.txt"), "no data");
    }

    @Test
    void bootstrappersBringDataPacks(@TempDir Path dir) throws Exception {
        Path folder = Files.createDirectory(dir.resolve("goods"));
        pack(folder);
        Path jar = dir.resolve("shop.jar");
        URI inside = URI.create("jar:" + jar.toUri() + "!/more");
        try (FileSystem made = FileSystems.newFileSystem(jar, Map.of("create", "true"))) {
            pack(Files.createDirectory(made.getPath("/more")));
        }
        DatapackManager none = (DatapackManager) Proxy.newProxyInstance(BootstrapEventsTest.class.getClassLoader(),
                new Class<?>[] {DatapackManager.class}, (proxy, method, args) ->
                        method.getName().equals("getPacks") ? List.of() : null);
        List<DatapackRegistrar> kept = new ArrayList<>();
        shop.getLifecycleManager().registerEventHandler(LifecycleEvents.DATAPACK_DISCOVERY, event -> {
            DatapackRegistrar registrar = event.registrar();
            kept.add(registrar);
            try {
                DiscoveredDatapack goods = registrar.discoverPack(folder, "goods",
                        c -> c.autoEnableOnServerStart(true).title(Component.text("The goods")));
                seen.add(goods.getName() + " " + goods.isRequired() + " " + goods.getSource());
                seen.add(registrar.discoverPack(inside, "more").getDescription());
                seen.add(String.valueOf(registrar.discoverPack(dir, "nothing")));
            } catch (IOException e) {
                seen.add(e);
            }
            registrar.removeDiscoveredPack("Shop/more");
            seen.add(registrar.getDiscoveredPacks().keySet());
        });
        PackDiscovery.run(none, Cause.INITIAL);

        assertEquals("Shop/goods true " + DatapackSource.PLUGIN, seen.get(0));
        assertEquals(List.of(Component.text("Goods"), "null", Set.of("Shop/goods")), seen.subList(1, 4));
        assertEquals(List.of("Shop/goods \"The goods\" 1 0 shop/function/a.mcfunction=say hi",
                "Shop/more \"more\" 0 0 shop/function/a.mcfunction=say hi", "remove Shop/more", "use"), TOLD);
        assertTrue(failure(() -> {
            try {
                kept.getFirst().discoverPack(folder, "late");
            } catch (IOException e) {
                throw new IllegalArgumentException(e);
            }
        }).contains("outside of lifecycle events"));
        TOLD.clear();
        Lifecycle.unregisterAll(BootstrapContext.class);
        PackDiscovery.run(none, Cause.RELOAD);
        assertEquals(List.of("clear"), TOLD, "the packs go with the plugin");
    }
}
