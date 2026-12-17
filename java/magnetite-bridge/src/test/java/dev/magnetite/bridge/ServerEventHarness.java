package dev.magnetite.bridge;

import static java.lang.foreign.ValueLayout.JAVA_BYTE;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.destroystokyo.paper.brigadier.BukkitBrigadierCommandSource;
import com.destroystokyo.paper.event.brigadier.AsyncPlayerSendSuggestionsEvent;
import com.destroystokyo.paper.event.brigadier.CommandRegisteredEvent;
import com.destroystokyo.paper.event.profile.FillProfileEvent;
import com.destroystokyo.paper.event.profile.LookupProfileEvent;
import com.destroystokyo.paper.event.profile.PreFillProfileEvent;
import com.destroystokyo.paper.event.profile.PreLookupProfileEvent;
import com.destroystokyo.paper.event.server.GS4QueryEvent;
import com.destroystokyo.paper.event.server.ServerExceptionEvent;
import com.destroystokyo.paper.event.server.WhitelistToggleEvent;
import com.destroystokyo.paper.loottable.LootableInventoryReplenishEvent;
import com.destroystokyo.paper.profile.ProfileProperty;
import com.mojang.brigadier.builder.LiteralArgumentBuilder;
import com.mojang.brigadier.context.StringRange;
import com.mojang.brigadier.suggestion.Suggestion;
import com.mojang.brigadier.suggestion.Suggestions;
import dev.magnetite.bridge.entity.PlayerProfiles;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.persistence.MagnetitePersistentDataContainer;
import dev.magnetite.bridge.server.MagnetiteServer;
import dev.magnetite.bridge.server.Text;
import dev.magnetite.bridge.world.StateBlockData;
import io.papermc.paper.event.packet.ClientTickEndEvent;
import io.papermc.paper.event.packet.UncheckedSignChangeEvent;
import io.papermc.paper.event.player.AsyncChatCommandDecorateEvent;
import io.papermc.paper.event.server.AsyncServerDataFixerRemoveBlockEntityEvent;
import io.papermc.paper.event.server.WhitelistStateUpdateEvent;
import io.papermc.paper.event.world.StructuresLocateEvent;
import io.papermc.paper.event.world.WorldDifficultyChangeEvent;
import io.papermc.paper.event.world.WorldGameRuleChangeEvent;
import io.papermc.paper.event.world.border.WorldBorderBoundsChangeEvent;
import io.papermc.paper.event.world.border.WorldBorderBoundsChangeFinishEvent;
import io.papermc.paper.event.world.border.WorldBorderCenterChangeEvent;
import io.papermc.paper.math.Position;
import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.format.TextColor;
import net.kyori.adventure.text.serializer.legacy.LegacyComponentSerializer;
import net.kyori.adventure.text.serializer.plain.PlainTextComponentSerializer;
import org.bukkit.Bukkit;
import org.bukkit.GameRules;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.World;
import org.bukkit.command.Command;
import org.bukkit.command.CommandSender;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.minecart.StorageMinecart;
import org.bukkit.event.command.UnknownCommandEvent;
import org.bukkit.event.entity.EntityRemoveEvent;
import org.bukkit.event.server.PluginEnableEvent;
import org.bukkit.event.world.AsyncStructureGenerateEvent;
import org.bukkit.event.world.AsyncStructureSpawnEvent;
import org.bukkit.generator.structure.Structure;
import org.bukkit.persistence.PersistentDataType;
import org.bukkit.plugin.Plugin;
import org.bukkit.util.StructureSearchResult;

/** Payloads of the server, world and profile events as Rust builds them. */
@SuppressWarnings({"deprecation", "removal"})
final class ServerEventHarness extends BodyEventHarness {

    private static final UUID ALEX = new UUID(5, 6);

    private ServerEventHarness(HookEventHarness.OnServer server, Plugin plugin) {
        super(server, plugin);
    }

    static void run(HookEventHarness.OnServer server) throws Exception {
        ServerEventHarness h = new ServerEventHarness(server, Bukkit.getPluginManager().getPlugin("AdapterBase"));
        try {
            h.queries();
            h.whitelist();
            h.typedLines();
            h.settings();
            h.borders();
            h.structures();
            h.lostBlockEntities();
            h.lootRefills();
            h.removedEntities();
            h.transformers();
            h.profiles();
            h.texts();
            h.faults();
            h.commands();
            h.pluginChanges();
        } finally {
            h.forget();
        }
    }

    private static Wire.Writer world() {
        return new Wire.Writer().i32(0);
    }

    private static double f64(Wire.Reader in) {
        return Double.longBitsToDouble(in.i64());
    }

    private static String plain(Component text) {
        return PlainTextComponentSerializer.plainText().serialize(text);
    }

    private static String json(String text) {
        return Text.toJson(Component.text(text));
    }

    // Some events run on worker threads and have long answers.
    private static byte[] onWorker(int kind, Wire.Writer payload) {
        byte[] bytes = payload.toBytes();
        int space = 1 << 16;
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment out = arena.allocate(space);
            int n = Upcalls.event(kind, arena.allocateFrom(JAVA_BYTE, bytes), bytes.length, out, space);
            return n <= 0 ? new byte[0] : out.asSlice(0, n).toArray(JAVA_BYTE);
        }
    }

    private void queries() throws Exception {
        on(GS4QueryEvent.class, e -> {
            GS4QueryEvent.QueryResponse r = e.getResponse();
            seen.add(e.getQueryType() + " " + e.getQuerierAddress().getHostAddress() + " " + r.getMotd() + " "
                    + r.getCurrentPlayers() + "/" + r.getMaxPlayers() + " " + r.getPlayers() + " "
                    + r.getPlugins().isEmpty());
            e.setResponse(r.toBuilder().motd("Other").maxPlayers(99).serverVersion("Mine").clearPlugins()
                    .plugins(GS4QueryEvent.QueryResponse.PluginInformation.of("A", "1"),
                            GS4QueryEvent.QueryResponse.PluginInformation.of("B", "2")).build());
        });
        Wire.Reader out = new Wire.Reader(onWorker(321, world().i32(1).text("10.0.0.7").text("Hello").text("26.4.1")
                .text("world").i32(1).i32(20).text("10.0.0.5").i32(25565).i32(1).text("Steve")));
        assertEquals(1, out.i32());
        assertEquals("Other 26.4.1 world", out.text() + " " + out.text() + " " + out.text());
        assertEquals(1, out.i32());
        assertEquals(99, out.i32());
        assertEquals("10.0.0.5", out.text());
        assertEquals(25565, out.i32());
        assertEquals("Mine: A 1; B 2", out.text());
        assertEquals(1, out.i32());
        assertEquals("Steve", out.text());
        expect("FULL 10.0.0.7 Hello 1/20 [Steve] false");
    }

    private void whitelist() throws Exception {
        on(WhitelistToggleEvent.class, e -> seen.add("toggle " + e.isEnabled()));
        on(WhitelistStateUpdateEvent.class, e -> {
            seen.add(e.getStatus() + " " + e.getPlayerProfile().getName() + " " + e.getPlayerProfile().getId());
            e.setCancelled(e.getStatus() == WhitelistStateUpdateEvent.WhitelistStatus.REMOVED);
        });
        fire(322, world().i32(1));
        assertEquals(0, fire(323, world().text("Alex").i64(5).i64(6).i32(1))[0]);
        assertEquals(1, fire(323, world().text("Alex").i64(5).i64(6).i32(0))[0]);
        expect("toggle true", "ADDED Alex " + ALEX, "REMOVED Alex " + ALEX);
    }

    private void typedLines() throws Exception {
        Wire.Writer unknown = world().i32(-1).text("fly me").text(json("Unknown command")).text(json("fly<--"));
        on(UnknownCommandEvent.class, e -> {
            seen.add(e.getSender().getName() + " " + e.getCommandLine() + " " + plain(e.message()));
            if (e.getCommandLine().equals("fly me")) {
                return;
            }
            e.message(e.getCommandLine().isEmpty() ? null : Component.text("No"));
        });
        assertEquals(0, fire(324, unknown)[0]);
        byte[] answer = fire(324, world().i32(STEVE).text("run").text(json("a")).text(json("b")));
        assertEquals(2, answer[0]);
        assertEquals("No", plain(Text.fromJson(rest(answer).text())));
        answer = fire(324, world().i32(STEVE).text("").text(json("a")).text(json("b")));
        assertEquals(2, answer[0]);
        assertEquals("", rest(answer).text());
        expect("CONSOLE fly me Unknown command\nfly<--", "Steve run a\nb", "Steve  a\nb");

        on(ClientTickEndEvent.class, e -> seen.add("tick " + e.getPlayer().getName()));
        fire(325, world().i32(STEVE));
        on(UncheckedSignChangeEvent.class, e -> {
            seen.add(e.getEditedBlockPosition().blockY() + " " + e.getSide() + " " + plain(e.lines().get(3)));
            refuse(e);
        });
        assertEquals(1, fire(326, world().i32(STEVE).i32(1).i32(64).i32(3).i32(1).text("a").text("b").text("c")
                .text("d"))[0]);
        expect("tick Steve", "64 FRONT d");

        on(AsyncPlayerSendSuggestionsEvent.class, e -> {
            seen.add(e.getBuffer() + " " + e.getSuggestions().getList().size() + " " + e.isCancelled());
            if (e.getBuffer().equals("/ga")) {
                StringRange range = StringRange.between(1, 3);
                e.setSuggestions(new Suggestions(range, List.of(new Suggestion(range, "gallop"))));
            }
        });
        Wire.Writer entries = world().i32(STEVE).text("/ga").i32(1).i32(2).i32(2).text("gamemode").text("")
                .text("gamerule").text(json("Rules"));
        answer = fire(327, entries);
        assertEquals(2, answer[0]);
        Wire.Reader out = rest(answer);
        assertEquals("1 2 1 gallop", out.i32() + " " + out.i32() + " " + out.i32() + " " + out.text());
        assertEquals("", out.text());
        assertEquals(1, fire(327, world().i32(STEVE).text("/zz").i32(1).i32(2).i32(0))[0], "nothing to send");
        expect("/ga 2 false", "/zz 0 true");

        on(AsyncChatCommandDecorateEvent.class, e -> {
            seen.add((e.player() == null ? "nobody" : e.player().getName()) + " " + plain(e.originalMessage()));
            e.result(Component.text("<" + plain(e.result()) + ">"));
            e.setCancelled(e.player() == null);
        });
        answer = fire(328, world().i32(STEVE).text(json("hi")));
        assertEquals(2, answer[0]);
        assertEquals("<hi>", plain(Text.fromJson(rest(answer).text())));
        assertEquals(0, fire(328, world().i32(-1).text(json("hi")))[0]);
        expect("Steve hi", "nobody hi");
    }

    private void settings() throws Exception {
        on(WorldDifficultyChangeEvent.class, e -> seen.add(e.getWorld().getName() + " " + e.getDifficulty() + " "
                + (e.getCommandSource() == null ? "-" : e.getCommandSource().getSender().getName())));
        fire(330, world().i32(STEVE).i32(3));
        fire(330, world().i32(-3).i32(0));
        expect("world HARD Steve", "world PEACEFUL -");
        on(WorldGameRuleChangeEvent.class, e -> {
            seen.add(e.getGameRule().getKey().getKey() + " " + e.getValue() + " " + e.getCommandSender().getName());
            e.setValue("false");
            e.setCancelled(e.getCommandSender().equals(Bukkit.getConsoleSender()));
        });
        byte[] answer = fire(331, world().i32(STEVE).text("keep_inventory").text("true"));
        assertEquals(0, answer[0]);
        assertEquals("false", rest(answer).text());
        assertEquals(1, fire(331, world().i32(-1).text("keep_inventory").text("true"))[0]);
        expect("keep_inventory true Steve", "keep_inventory true CONSOLE");
    }

    private void borders() throws Exception {
        on(WorldBorderBoundsChangeEvent.class, e -> {
            seen.add(e.getType() + " " + e.getOldSize() + " " + e.getNewSize() + " " + e.getDurationTicks());
            e.setCancelled(e.getType() == WorldBorderBoundsChangeEvent.Type.INSTANT_MOVE);
            e.setNewSize(50);
            e.setDurationTicks(7);
        });
        byte[] answer = fire(332, doubles(world().i32(1), 100, 200).i64(40));
        assertEquals(0, answer[0]);
        Wire.Reader out = rest(answer);
        assertEquals(50, f64(out));
        assertEquals(7, out.i64());
        assertEquals(1, fire(332, doubles(world().i32(0), 100, 200).i64(0))[0]);
        on(WorldBorderBoundsChangeFinishEvent.class, e -> seen.add("end " + e.getOldSize() + " " + e.getNewSize()
                + " " + e.getDuration() + " " + e.getWorldBorder().equals(e.getWorld().getWorldBorder())));
        fire(333, doubles(world(), 100, 200, 40));
        on(WorldBorderCenterChangeEvent.class, e -> {
            seen.add(e.getOldCenter().getX() + " " + e.getNewCenter().getZ());
            e.setNewCenter(new Location(e.getWorld(), 8, 0, 9));
        });
        out = rest(fire(334, doubles(world(), 1, 2, 3, 4)));
        assertEquals("8.0 9.0", f64(out) + " " + f64(out));
        expect("STARTED_MOVE 100.0 200.0 40", "INSTANT_MOVE 100.0 200.0 0", "end 100.0 200.0 40.0 true", "1.0 4.0");
    }

    private static Wire.Writer search(int radius) {
        return at(1, 64, 2).i32(radius).i32(1).i32(1).text("minecraft:igloo");
    }

    private static Wire.Writer site() {
        return world().text("minecraft:igloo").i32(2).i32(3).i32(32).i32(60).i32(48).i32(40).i32(70).i32(56);
    }

    private void structures() throws Exception {
        on(StructuresLocateEvent.class, e -> {
            seen.add(e.getOrigin().getBlockX() + " " + e.getRadius() + " " + e.shouldFindUnexplored() + " "
                    + e.getStructures().size());
            if (e.getRadius() == 1) {
                refuse(e);
            } else if (e.getRadius() == 2) {
                e.setResult(new StructuresLocateEvent.Result(Position.block(5, 6, 7), e.getStructures().getFirst()));
            } else {
                e.setRadius(9);
            }
        });
        assertEquals(1, fire(329, search(1))[0]);
        byte[] answer = fire(329, search(2));
        assertEquals(2, answer[0]);
        Wire.Reader out = rest(answer);
        assertEquals("5 6 7 minecraft:igloo", out.i32() + " " + out.i32() + " " + out.i32() + " " + out.text());
        answer = fire(329, search(3));
        assertEquals(4, answer[0]);
        out = rest(answer);
        assertEquals("1 64 2 9 1 1 minecraft:igloo", out.i32() + " " + out.i32() + " " + out.i32() + " " + out.i32()
                + " " + out.i32() + " " + out.i32() + " " + out.text());
        expect("1 1 true 1", "1 2 true 1", "1 3 true 1");

        on(AsyncStructureSpawnEvent.class, e -> {
            seen.add(e.getStructure().getKey().getKey() + " " + e.getChunkX() + " "
                    + e.getBoundingBox().getMaxY() + " " + e.isAsynchronous());
            refuse(e);
        });
        assertEquals(1, onWorker(335, site())[0]);
        on(AsyncStructureGenerateEvent.class, e -> seen.add(e.getCause() + " " + e.getChunkZ()));
        assertEquals(0, new Wire.Reader(onWorker(336, site().i32(0))).i32(), "nothing to transform");
        assertEquals(0, new Wire.Reader(fire(336, site().i32(1))).i32());
        expect("igloo 2 70.0 true", "WORLD_GENERATION 3", "COMMAND 3");
    }

    private void lostBlockEntities() throws Exception {
        NamespacedKey owner = new NamespacedKey("harness", "owner");
        on(AsyncServerDataFixerRemoveBlockEntityEvent.class, e -> seen.add(e.getWorldKey() + " "
                + e.getBlockEntityType() + " " + e.getBlockPosition().blockY() + " " + e.isAsynchronous() + " "
                + e.getPersistentDataContainerView().get(owner, PersistentDataType.STRING)));
        MagnetitePersistentDataContainer held = new MagnetitePersistentDataContainer();
        held.set(owner, PersistentDataType.STRING, "Steve");
        Wire.Writer lost = world().text("minecraft:overworld").text("minecraft:bed").i32(1).i32(-60).i32(3)
                .bytes(Nbt.encode(held.toNbt()));
        assertEquals(0, onWorker(343, lost).length);
        expect("minecraft:overworld minecraft:bed -60 true Steve");
    }

    private void lootRefills() throws Exception {
        on(LootableInventoryReplenishEvent.class, e -> {
            seen.add(e.getPlayer().getName() + " " + e.isCancelled() + " "
                    + (e.getInventory() instanceof StorageMinecart) + " " + e.getInventory().isRefillEnabled());
            e.setCancelled(!e.isCancelled());
        });
        assertEquals(0, fire(344, cart(1))[0], "a plugin lets a player loot again");
        assertEquals(1, fire(344, cart(0))[0]);
        expect("Steve true true false", "Steve false true false");
    }

    private void removedEntities() throws Exception {
        on(EntityRemoveEvent.class, e -> seen.add(e.getEntity().getType() + " " + e.getCause()));
        for (EntityRemoveEvent.Cause cause : EntityRemoveEvent.Cause.values()) {
            Wire.Writer w = new Wire.Writer().i32(0).i32(901).text("minecraft:chest_minecart");
            fire(346, w.i64(0).i64(0).i64(0).text(cause.name()));
            expect("CHEST_MINECART " + cause);
        }
    }

    private static Wire.Writer cart(int refused) {
        Wire.Writer w = world().i32(STEVE).i32(1).i32(901).text("minecraft:chest_minecart");
        return w.i64(0).i64(0).i64(0).i32(refused);
    }

    private void transformers() throws Exception {
        NamespacedKey key = new NamespacedKey("harness", "swap");
        int grass = (Integer) server.run(() -> stateOf(Material.GRASS_BLOCK));
        on(AsyncStructureGenerateEvent.class, e -> {
            e.setBlockTransformer(key, (region, x, y, z, current, state) -> {
                seen.add(x + " " + y + " " + z + " " + state.getOriginal().getType() + " over "
                        + state.getWorld().getType());
                current.setType(y == 1 ? Material.GRASS_BLOCK : current.getType());
                return current;
            });
            e.setEntityTransformer(key, (region, x, y, z, entity, allowed) -> {
                seen.add(entity.getType() + " " + x + " " + allowed);
                if (entity.getType() == EntityType.COW) {
                    entity.setCustomNameVisible(true);
                }
                return entity.getType() != EntityType.PIG;
            });
        });
        int token = new Wire.Reader(onWorker(336, site().i32(0))).i32();
        assertTrue(token > 0);
        expect("WORLD_GENERATION 3");
        Wire.Writer w = world().i32(token).i32(2).i32(3).i32(0).i32(1024);
        for (int i = 0; i < 1024; i++) {
            w.i32(0);
        }
        w.i32(2).i32(33).i32(1).i32(50).i32(STONE).i32(33).i32(2).i32(50).i32(STONE);
        w.i32(0).i32(3);
        for (String kind : new String[] {"pig", "cow", "sheep"}) {
            w.bytes(Nbt.encode(Map.of("id", "minecraft:" + kind, "Pos", List.of(34.5, 2.0, 50.5))));
        }
        Wire.Reader out = new Wire.Reader(onWorker(337, w));
        assertEquals(1024, out.i32());
        List<Integer> changed = new ArrayList<>();
        for (int i = 0; i < 1024; i++) {
            int state = out.i32();
            if (state != 0) {
                changed.add(i);
                changed.add(state);
            }
        }
        int spot = 2 << 4 | 1;
        assertEquals(List.of(256 + spot, grass, 512 + spot, STONE), changed);
        assertEquals("0 2 1", out.i32() + " " + out.i32() + " " + out.i32());
        assertEquals(0, out.i32(), "no block entities");
        assertEquals(1, out.i32());
        Map<String, Object> cow = Nbt.decodeCompound(out.bytes());
        assertEquals("minecraft:cow", cow.get("id"));
        assertNotNull(cow.get("CustomNameVisible"));
        assertFalse(out.hasMore());
        expect("33 1 50 STONE over AIR", "33 2 50 STONE over AIR", "PIG 34 true", "COW 34 true", "SHEEP 34 true");
    }

    private static int stateOf(Material material) {
        return StateBlockData.stateOf(material.createBlockData());
    }

    private void texts() {
        Component hex = Component.text("x", TextColor.color(0x12ab34));
        assertEquals("\u00a7x\u00a71\u00a72\u00a7a\u00a7b\u00a73\u00a74x",
                LegacyComponentSerializer.legacySection().serialize(hex));
        Component own = Component.translatable("harness.text", "%2$s is 100%% of %1$s", Component.text("a"),
                Component.text("b"));
        assertEquals("b is 100% of a", plain(own));
        assertEquals("harness.none", plain(Component.translatable("harness.none")));
    }

    private void faults() throws Exception {
        on(ServerExceptionEvent.class, e -> {
            seen.add(e.getException().getClass().getSimpleName() + " " + e.getException().getCause().getMessage());
            throw new IllegalStateException("Not reported again");
        });
        on(PluginEnableEvent.class, e -> {
            throw new IllegalStateException("Broken listener");
        });
        Plugin plugin = Bukkit.getPluginManager().getPlugin("AdapterBase");
        server.run(() -> {
            Bukkit.getPluginManager().callEvent(new PluginEnableEvent(plugin));
            return null;
        });
        expect("ServerEventException Broken listener");
        forget();
    }

    private void shape(CommandRegisteredEvent<BukkitBrigadierCommandSource> event) {
        String label = event.getCommandLabel();
        if (label.equals("unseen")) {
            refuse(event);
        } else if (label.equals("rawshape") || label.equals("shaped")) {
            event.setRawCommand(label.equals("rawshape"));
            event.setLiteral(LiteralArgumentBuilder.<BukkitBrigadierCommandSource>literal(label)
                    .executes(event.getBrigadierCommand())
                    .then(LiteralArgumentBuilder.<BukkitBrigadierCommandSource>literal("now").executes(context -> {
                        seen.add("node " + context.getSource().getBukkitSender().getName());
                        return 1;
                    })).build());
        }
    }

    @SuppressWarnings("unchecked")
    private void commands() throws Exception {
        for (String name : new String[] {"shaped", "rawshape", "unseen", "greedy"}) {
            Bukkit.getCommandMap().register("harness", new Command(name) {
                @Override
                public boolean execute(CommandSender sender, String label, String[] args) {
                    seen.add("bukkit " + label + " " + args.length);
                    return true;
                }
            });
        }
        on(CommandRegisteredEvent.class, e -> shape(e));
        MagnetiteServer running = (MagnetiteServer) Bukkit.getServer();
        server.run(() -> {
            running.commands().announce();
            for (String line : new String[] {"shaped now", "shaped", "rawshape now", "greedy a b", "unseen"}) {
                Bukkit.dispatchCommand(Bukkit.getConsoleSender(), line);
            }
            return null;
        });
        expect("node CONSOLE", "bukkit shaped 0", "bukkit rawshape 1", "bukkit greedy 2", "bukkit unseen 0");
        assertTrue(running.commands().hides("unseen"));
        assertFalse(running.commands().hides("greedy"));
        Command greedy = Bukkit.getCommandMap().getCommand("greedy");
        assertFalse(running.commands().hasNodes("greedy", greedy));
        server.run(() -> {
            for (String name : new String[] {"shaped", "rawshape", "unseen", "greedy"}) {
                Bukkit.getCommandMap().getKnownCommands().remove(name);
                Bukkit.getCommandMap().getKnownCommands().remove("harness:" + name);
            }
            return null;
        });
    }

    private void pluginChanges() throws Exception {
        World world = Bukkit.getWorlds().getFirst();
        on(WorldGameRuleChangeEvent.class, e -> {
            seen.add("rule " + e.getValue() + " " + e.getCommandSender());
            refuse(e);
        });
        on(WorldDifficultyChangeEvent.class, e -> seen.add("difficulty " + e.getDifficulty()));
        on(StructuresLocateEvent.class, e -> {
            seen.add("search " + e.getStructures().size());
            e.setResult(new StructuresLocateEvent.Result(Position.block(5, 6, 7), e.getStructures().getFirst()));
        });
        on(WhitelistToggleEvent.class, e -> seen.add("whitelist " + e.isEnabled()));
        server.run(() -> {
            seen.clear();
            assertFalse(world.setGameRule(GameRules.KEEP_INVENTORY, true));
            world.setDifficulty(world.getDifficulty());
            StructureSearchResult found = world.locateNearestStructure(new Location(world, 0, 0, 0),
                    Structure.IGLOO, 5, false);
            assertNotNull(found);
            assertEquals(7, found.getLocation().getBlockZ());
            boolean before = Bukkit.hasWhitelist();
            Bukkit.setWhitelist(before);
            return null;
        });
        assertEquals("rule true null", seen.getFirst());
        String difficulty = "difficulty " + world.getDifficulty();
        assertEquals(1, seen.stream().filter(difficulty::equals).count(), "only the changed world");
        assertTrue(seen.contains("search 1"));
        assertTrue(seen.getLast().startsWith("whitelist "));
        seen.clear();
    }

    private void profiles() throws Exception {
        on(PreLookupProfileEvent.class, e -> {
            seen.add("before " + e.getName());
            e.setUUID(e.getName().equals("Alex") ? ALEX : null);
        });
        Wire.Reader out = new Wire.Reader(onWorker(338, world().text("Alex")));
        assertEquals(1, out.i32());
        assertEquals(ALEX, new UUID(out.i64(), out.i64()));
        assertEquals(0, new Wire.Reader(onWorker(338, world().text("Steve"))).i32());
        on(LookupProfileEvent.class, e -> seen.add("found " + e.getName() + " " + e.getId()));
        onWorker(339, world().i64(5).i64(6).text("Alex"));
        on(PreFillProfileEvent.class, e -> {
            seen.add("fill " + e.getPlayerProfile().getName());
            e.setProperties(List.of(new ProfileProperty("textures", "skin", "signed")));
        });
        out = new Wire.Reader(onWorker(340, world().i64(5).i64(6).text("Alex")));
        assertEquals("Alex 1 textures skin 1 signed", out.text() + " " + out.i32() + " " + out.text() + " "
                + out.text() + " " + out.i32() + " " + out.text());
        on(FillProfileEvent.class, e -> {
            seen.add("filled " + e.getProperties().size());
            e.getPlayerProfile().setProperty(new ProfileProperty("more", "1"));
        });
        Wire.Writer filled = world().i64(5).i64(6).text("Alex");
        PlayerProfiles.writeProperties(filled, List.of(new ProfileProperty("textures", "skin")));
        assertEquals(2, new Wire.Reader(onWorker(341, filled)).i32());
        expect("before Alex", "before Steve", "found Alex " + ALEX, "fill Alex", "filled 1");
    }
}
