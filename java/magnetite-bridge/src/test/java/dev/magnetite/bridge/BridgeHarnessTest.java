package dev.magnetite.bridge;

import static java.lang.foreign.ValueLayout.JAVA_BYTE;
import static java.lang.foreign.ValueLayout.JAVA_DOUBLE;
import static java.lang.foreign.ValueLayout.JAVA_INT;
import static java.lang.foreign.ValueLayout.JAVA_LONG;
import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import dev.magnetite.bridge.NativeTable.Kind;
import dev.magnetite.bridge.NativeTable.Slot;
import dev.magnetite.bridge.server.Dispatcher;
import dev.magnetite.bridge.server.MagnetiteServer;
import dev.magnetite.bridge.server.SyncLoadFinder;
import java.io.IOException;
import java.lang.foreign.Arena;
import java.lang.foreign.Linker;
import java.lang.foreign.MemorySegment;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.Comparator;
import java.util.List;
import java.util.Locale;
import java.util.UUID;
import java.util.concurrent.Callable;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicReference;
import java.util.stream.Stream;
import net.kyori.adventure.text.serializer.gson.GsonComponentSerializer;
import net.kyori.adventure.text.serializer.plain.PlainTextComponentSerializer;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.GameMode;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.block.BlockFace;
import org.bukkit.entity.Player;
import org.bukkit.event.player.PlayerGameModeChangeEvent;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.meta.ItemMeta;
import org.bukkit.plugin.Plugin;
import org.bukkit.scoreboard.Scoreboard;
import org.junit.jupiter.api.AfterAll;
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.MethodOrderer;
import org.junit.jupiter.api.Order;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.TestMethodOrder;

/** Drives the bridge exactly like the Rust host would. */
@SuppressWarnings("restricted")
@TestMethodOrder(MethodOrderer.OrderAnnotation.class)
class BridgeHarnessTest {

    private static final int STEVE = 7;
    private static final int ALEX = 8;
    private static final UUID STEVE_UUID = UUID.fromString("00000000-0000-0000-0000-000000000007");
    private static final UUID ALEX_UUID = UUID.fromString("00000000-0000-0000-0000-000000000008");

    private static final Arena ARENA = Arena.global();
    private static final ExecutorService SERVER = Executors.newSingleThreadExecutor(r -> new Thread(r, "rust-tick"));
    private static MemorySegment table;
    private static MemorySegment flags;
    private static MethodHandle upRunTasks;
    private static MethodHandle upJoin;
    private static MethodHandle upQuit;
    private static MethodHandle upMoves;
    private static MethodHandle upChat;
    private static MethodHandle upCommand;
    private static MethodHandle upShutdown;
    private static MethodHandle upNoop;

    @BeforeAll
    static void boot() throws Exception {
        Path root = Path.of("build", "harness");
        deleteTree(root);
        Path plugins = Files.createDirectories(root.resolve("plugins"));
        Path jar = Path.of(System.getProperty("magnetite.test.plugin"));
        Files.copy(jar, plugins.resolve("magnetite-testplugin.jar"), StandardCopyOption.REPLACE_EXISTING);
        System.setProperty("magnetite.plugins", plugins.toString());
        // A dummy community adapter that extends a dummy plugin loads from the adapters folder.
        Path adapters = root.resolve("adapters");
        writeAdapterJars(root, plugins, adapters);
        System.setProperty(MagnetiteServer.ADAPTERS_PROPERTY, adapters.toString());
        // The fakes below are Java upcall stubs, which a critical downcall must not enter.
        System.setProperty(NativeTable.CRITICAL_PROPERTY, "false");

        // These fakes model an ABI 2 table, the version 3 slots stay on their fallbacks.
        table = ARENA.allocate(NativeTable.V2_TABLE_SIZE, 8);
        table.set(JAVA_INT, 0, 2);
        table.set(JAVA_INT, 4, NativeTable.V2_TABLE_SIZE);
        Linker linker = Linker.nativeLinker();
        MethodHandles.Lookup lookup = MethodHandles.lookup();
        for (Slot slot : Slot.values()) {
            if (slot.since() <= 2 && slot.kind() == Kind.DOWNCALL) {
                MethodHandle fake = lookup.findStatic(FakeRust.class, camel(slot.name()), slot.descriptor().toMethodType());
                table.set(JAVA_LONG, slot.offset(), linker.upcallStub(fake, slot.descriptor(), ARENA).address());
            }
        }
        flags = ARENA.allocate(EventKind.values().length);
        table.set(JAVA_LONG, Slot.EVENT_FLAGS.offset(), flags.address());
        table.set(JAVA_LONG, Slot.EVENT_KINDS.offset(), EventKind.values().length);

        onServer(() -> {
            Bootstrap.init(table.address(), 2);
            return null;
        });

        upRunTasks = upcall(Slot.UP_RUN_TASKS);
        upJoin = upcall(Slot.UP_PLAYER_JOIN);
        upQuit = upcall(Slot.UP_PLAYER_QUIT);
        upMoves = upcall(Slot.UP_PLAYER_MOVES);
        upChat = upcall(Slot.UP_PLAYER_CHAT);
        upCommand = upcall(Slot.UP_PLAYER_COMMAND);
        upShutdown = upcall(Slot.UP_SHUTDOWN);
        upNoop = upcall(Slot.UP_NOOP);
    }

    @AfterAll
    static void stop() {
        SERVER.shutdownNow();
    }

    @Test
    @Order(1)
    void initBindsTableAndEnablesPlugin() throws Exception {
        assertTrue(Bootstrap.isInitialized());
        assertEquals(ServerThread.NAME, onServer(() -> Thread.currentThread().getName()));
        assertTrue(onServer(Bukkit::isPrimaryThread));
        assertFalse(Bukkit.isPrimaryThread(), "the JUnit thread is not primary");
        assertEquals("Magnetite", Bukkit.getName());
        Plugin plugin = Bukkit.getPluginManager().getPlugin("MagnetiteTest");
        assertNotNull(plugin);
        assertTrue(plugin.isEnabled());
        assertTrue(logged("This server is running Magnetite version"));
        assertTrue(logged("[MagnetiteTest] MagnetiteTest enabled"), "plugin logger is prefixed with the plugin name");
        plugin.getSLF4JLogger().info("slf4j routed");
        assertTrue(logged("2 [MagnetiteTest] slf4j routed"), "SLF4J reaches the Rust log through JUL");
        log4j(plugin).warn("log4j routed");
        assertTrue(logged("3 [MagnetiteTest] log4j routed"), "Log4j API reaches the Rust log through JUL");
        assertEquals(3, Bukkit.getWorlds().size());
        assertEquals("world", Bukkit.getWorlds().getFirst().getName());
        // Join has a plugin listener, quit only the bridge itself, commands come from plugin.yml.
        assertArrayEquals(new byte[] {7, 1, 7, 7, 7, 0, 0, 7, 0}, flags.toArray(JAVA_BYTE));
    }

    @Test
    @Order(2)
    void joinGreetsAndBroadcasts() throws Exception {
        FakeRust.PLAYERS.put(STEVE, new FakeRust.FakePlayer(STEVE, "Steve", STEVE_UUID, 0, 64, 0));
        FakeRust.PLAYERS.put(ALEX, new FakeRust.FakePlayer(ALEX, "Alex", ALEX_UUID, 10, 64, 10));
        call(upJoin, STEVE);
        call(upJoin, ALEX);

        assertTrue(plainMessages(STEVE).contains("Hello Steve from MagnetiteTest"));
        assertTrue(plainMessages(ALEX).contains("Hello Alex from MagnetiteTest"));
        String join = FakeRust.BROADCASTS.get(FakeRust.BROADCASTS.size() - 2);
        assertEquals("Steve joined the game", plain(join));
        assertTrue(join.contains("yellow"), join);

        Player byName = Bukkit.getPlayerExact("steve");
        assertNotNull(byName);
        assertSame(byName, Bukkit.getPlayer(STEVE_UUID));
        assertSame(byName, Bukkit.getOnlinePlayers().iterator().next());
        assertSame(byName, Bukkit.getPlayer("Ste"));
        assertEquals(STEVE, byName.getEntityId());
        assertEquals(2, Bukkit.getOnlinePlayers().size());
        assertEquals(64.0, byName.getLocation().getY());

        Plugin plugin = Bukkit.getPluginManager().getPlugin("MagnetiteTest");
        assertNotNull(plugin);
        List<Boolean> perms = onServer(() -> {
            boolean user = byName.hasPermission(org.bukkit.Server.BROADCAST_CHANNEL_USERS);
            boolean adminBefore = byName.hasPermission(org.bukkit.Server.BROADCAST_CHANNEL_ADMINISTRATIVE);
            byName.setOp(true);
            boolean adminAfter = byName.hasPermission(org.bukkit.Server.BROADCAST_CHANNEL_ADMINISTRATIVE);
            byName.setOp(false);
            byName.addAttachment(plugin, "magnetite.test", true);
            boolean attached = byName.hasPermission("magnetite.test") && byName.isPermissionSet("magnetite.test");
            return List.of(user, adminBefore, adminAfter, attached);
        });
        assertEquals(List.of(true, false, true, true), perms);
    }

    @Test
    @Order(3)
    void movesAreCancelledPastX200() throws Exception {
        int[] ids = {STEVE, STEVE, ALEX};
        double[] moves = {
            0, 64, 0, 0, 0, 10, 64, 0, 0, 0,
            10, 64, 0, 0, 0, 250, 64, 0, 0, 0,
            10, 64, 10, 0, 0, 201, 64, 10, 0, 0,
        };
        byte[] cancelled = onServer(() -> {
            try (Arena arena = Arena.ofConfined()) {
                MemorySegment idSeg = arena.allocateFrom(JAVA_INT, ids);
                MemorySegment moveSeg = arena.allocateFrom(JAVA_DOUBLE, moves);
                MemorySegment cancelSeg = arena.allocate(ids.length);
                invoke(upMoves, ids.length, idSeg, moveSeg, cancelSeg);
                return cancelSeg.toArray(JAVA_BYTE);
            }
        });
        assertArrayEquals(new byte[] {0, 1, 1}, cancelled);
    }

    @Test
    @Order(4)
    void chatIsFormattedOrBlocked() throws Exception {
        int before = FakeRust.BROADCASTS.size();
        // Without the host call Java sends chat itself, from the async chat thread.
        assertEquals(1, text(upChat, STEVE, "hello world"));
        for (int i = 0; i < 200 && FakeRust.BROADCASTS.size() == before; i++) {
            Thread.sleep(10);
        }
        assertEquals(before + 1, FakeRust.BROADCASTS.size());
        assertEquals("[MT] Steve: hello world", plain(FakeRust.BROADCASTS.getLast()));

        assertEquals(1, text(upChat, STEVE, "blocked"));
        Thread.sleep(300);
        assertEquals(before + 1, FakeRust.BROADCASTS.size(), "a cancelled chat line is not broadcast");
    }

    @Test
    @Order(5)
    void commandsRunOnTheServerThread() throws Exception {
        assertEquals(1, text(upCommand, STEVE, "mt ping"));
        assertEquals("pong tick=100 thread=Server thread primary=true", lastMessage(STEVE));

        assertEquals(0, text(upCommand, STEVE, "/mt ping"), "a second slash belongs to the label, so Rust gets it");

        assertEquals(1, text(upCommand, STEVE, "mt tp Alex 123.5 70 -5"));
        assertEquals("moved Alex to 123.5", lastMessage(STEVE));
        assertEquals(123.5, FakeRust.PLAYERS.get(ALEX).location()[0]);

        assertEquals(1, text(upCommand, STEVE, "mt count"));
        String count = lastMessage(STEVE);
        assertTrue(count.startsWith("count {") && count.contains("Steve=1") && count.contains("Alex=1"), count);

        assertEquals(0, text(upCommand, STEVE, "gamemode creative"), "unknown commands go back to Rust");
        assertEquals(1, text(upCommand, 999, "mt ping"), "a vanished player is handled without a crash");
    }

    @Test
    @Order(6)
    void commandListTabCompletionAndConsoleForAbi2() throws Exception {
        Dispatcher dispatcher = ((MagnetiteServer) Bukkit.getServer()).dispatcher();
        Player steve = Bukkit.getPlayerExact("Steve");
        assertNotNull(steve);

        List<String> visible = List.of(onServer(() -> dispatcher.commandsFor(STEVE)).split("\n"));
        assertTrue(visible.contains("mt") && visible.contains("magnetitetest:mt"), visible.toString());
        assertFalse(visible.contains("mtadmin"), "operator only commands are hidden");
        onServer(() -> {
            steve.setOp(true);
            return null;
        });
        assertTrue(List.of(onServer(() -> dispatcher.commandsFor(STEVE)).split("\n")).contains("mtadmin"));
        onServer(() -> {
            steve.setOp(false);
            return null;
        });
        assertEquals("", onServer(() -> dispatcher.commandsFor(999)), "unknown players see nothing");

        // Mark one asks the plugin command alone, the answer starts with mark two and the UTF-16 start.
        assertEquals(List.of("\u00023", "ping"), onServer(() -> dispatcher.tabComplete(STEVE, "\u0001mt p")));
        assertEquals(List.of("\u00023", "announce", "async", "bench", "block", "count", "gui", "op", "ping", "timer", "title",
                "tp"), onServer(() -> dispatcher.tabComplete(STEVE, "\u0001mt ")));
        // Like Brigadier, a completion equal to the typed word is left out.
        assertEquals(List.of("\u00023"), onServer(() -> dispatcher.tabComplete(STEVE, "\u0001mt ping")));
        assertEquals(List.of("\u0003"), onServer(() -> dispatcher.tabComplete(STEVE, "\u0001nosuchcommand x")),
                "an unknown label goes back to Rust");
        // Off the Server thread the command completer still runs on it, at the next tick.
        CompletableFuture<List<String>> offThread = CompletableFuture.supplyAsync(() -> dispatcher.pluginComplete(steve, "mt t"));
        long deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(5);
        while (!offThread.isDone() && System.nanoTime() < deadline) {
            runTicks(1);
            Thread.sleep(5);
        }
        assertEquals(List.of("\u00023", "timer", "title", "tp"), offThread.get(1, TimeUnit.SECONDS));

        int before = FakeRust.LOGS.size();
        assertEquals(1, (int) onServer(() -> dispatcher.consoleCommand("mt count")));
        assertTrue(FakeRust.LOGS.subList(before, FakeRust.LOGS.size()).stream().anyMatch(l -> l.contains("count {")),
                "console output goes to the log");
        assertEquals(0, (int) onServer(() -> dispatcher.consoleCommand("/mt count")),
                "Rust took the one slash off, a second one belongs to the label");
        assertEquals(1, (int) onServer(() -> dispatcher.consoleCommand("/mtwand")), "a slash label runs");
        assertEquals(0, (int) onServer(() -> dispatcher.consoleCommand("gamemode creative")),
                "unknown console commands go back to Rust");

        // The console may use every Java command, which its completion needs.
        List<String> console = List.of(onServer(() -> dispatcher.commandsFor(-1)).split("\n"));
        assertTrue(console.contains("mt") && console.contains("mtadmin") && console.contains("/mtwand"),
                console.toString());
        assertTrue(console.stream().noneMatch(l -> l.startsWith("\u0001") || l.startsWith("\u0003")),
                "no vanilla marks for the console");

        // AsyncPlayerSendCommandsEvent gets copies, Bukkit commands greedy and Brigadier ones whole.
        java.util.Map<String, com.mojang.brigadier.tree.CommandNode<io.papermc.paper.command.brigadier.CommandSourceStack>> placed =
                new java.util.HashMap<>();
        com.mojang.brigadier.tree.RootCommandNode<io.papermc.paper.command.brigadier.CommandSourceStack> root = onServer(
                () -> ((MagnetiteServer) Bukkit.getServer()).commands().eventRoot(steve, List.of("mt", "mtbrig", "magnetitetest:mtbrig", "give"),
                        placed));
        assertTrue(dev.magnetite.bridge.command.MagnetiteCommands.greedyForm(root.getChild("mt")));
        assertNotNull(root.getChild("magnetitetest:mtbrig").getChild("text"), "the Brigadier copy keeps its argument");
        assertSame(root.getChild("magnetitetest:mtbrig"), root.getChild("mtbrig").getRedirect(),
                "the label redirects to the copy of the namespaced node, like Paper registers it");
        assertTrue(root.getChild("give").getChildren().isEmpty(), "a vanilla label is a bare literal");
        assertEquals(placed.get("mt"), root.getChild("mt"));
        assertEquals(4, placed.size());

        // Sync loads are only recorded with the Paper startup flag.
        assertFalse(SyncLoadFinder.ENABLED);
        assertEquals("{\"worlds\":[]}", SyncLoadFinder.serialize().toString());
    }

    @Test
    @Order(6)
    @SuppressWarnings("deprecation")
    void version2UpcallsThroughTheTable() throws Exception {
        Plugin plugin = Bukkit.getPluginManager().getPlugin("MagnetiteTest");
        assertNotNull(plugin);

        // The command list and completions follow the buffer rule, a short buffer gets the full length.
        String labels = onServer(() -> {
            try (Arena arena = Arena.ofConfined()) {
                MemorySegment small = arena.allocate(4);
                int full = (int) invoke(upcall(Slot.UP_COMMANDS), STEVE, small, 4);
                assertTrue(full > 4, "labels do not fit four bytes");
                MemorySegment out = arena.allocate(full);
                assertEquals(full, (int) invoke(upcall(Slot.UP_COMMANDS), STEVE, out, full));
                return new String(out.toArray(JAVA_BYTE), StandardCharsets.UTF_8);
            }
        });
        assertTrue(List.of(labels.split("\n")).contains("mt"), labels);
        String completions = onServer(() -> {
            try (Arena arena = Arena.ofConfined()) {
                byte[] line = "\u0001mt ti".getBytes(StandardCharsets.UTF_8);
                MemorySegment out = arena.allocate(256);
                int n = (int) invoke(upcall(Slot.UP_TAB_COMPLETE), STEVE, arena.allocateFrom(JAVA_BYTE, line),
                        line.length, out, 256);
                return new String(out.asSlice(0, n).toArray(JAVA_BYTE), StandardCharsets.UTF_8);
            }
        });
        assertEquals("\u00023\ntimer\ntitle", completions);
        assertEquals(1, consoleLine("mt announce hello"));
        assertEquals("announce hello from CONSOLE", plain(FakeRust.BROADCASTS.getLast()));
        assertEquals(0, consoleLine("say hi"), "vanilla console commands go back to Rust");

        // Pre login runs on the calling thread, here the JUnit thread like a Rust login worker.
        onServer(() -> {
            Bukkit.getPluginManager().registerEvent(org.bukkit.event.player.AsyncPlayerPreLoginEvent.class,
                    new org.bukkit.event.Listener() { }, org.bukkit.event.EventPriority.NORMAL, (listener, event) -> {
                        var pre = (org.bukkit.event.player.AsyncPlayerPreLoginEvent) event;
                        if (pre.getName().equals("Mallory")) {
                            pre.disallow(org.bukkit.event.player.AsyncPlayerPreLoginEvent.Result.KICK_BANNED,
                                    Component.text("no Mallory"));
                        }
                    }, plugin);
            Bukkit.getPluginManager().registerEvent(org.bukkit.event.player.PlayerLoginEvent.class,
                    new org.bukkit.event.Listener() { }, org.bukkit.event.EventPriority.NORMAL, (listener, event) -> {
                        var login = (org.bukkit.event.player.PlayerLoginEvent) event;
                        if (login.getPlayer().getName().equals("Eve")) {
                            login.disallow(org.bukkit.event.player.PlayerLoginEvent.Result.KICK_OTHER,
                                    Component.text("no Eve"));
                        }
                    }, plugin);
            return null;
        });
        assertEquals(7, flags.get(JAVA_BYTE, EventKind.PRE_LOGIN.index()));
        assertEquals(7, flags.get(JAVA_BYTE, EventKind.LOGIN.index()));
        assertEquals(0, preLogin(UUID.randomUUID(), "Bob"), "allowed");
        String denied = preLoginReason(UUID.randomUUID(), "Mallory");
        assertEquals("no Mallory", plain(denied));
        assertFalse(Thread.currentThread().getName().equals(ServerThread.NAME));

        int kai = 20;
        int eve = 21;
        FakeRust.PLAYERS.put(kai, new FakeRust.FakePlayer(kai, "Kai", UUID.randomUUID(), 0, 64, 0));
        FakeRust.PLAYERS.put(eve, new FakeRust.FakePlayer(eve, "Eve", UUID.randomUUID(), 0, 64, 0));
        assertEquals(0, login(kai), "Kai may log in");
        assertNotNull(Bukkit.getPlayerExact("Kai"), "login creates the player before the join");
        int verdict = login(eve);
        assertTrue(verdict > 1, "Eve is denied");
        assertNull(Bukkit.getPlayerExact("Eve"), "a denied login drops the player");

        // The client registers channels, then a registered plugin channel receives a payload.
        List<byte[]> received = new java.util.concurrent.CopyOnWriteArrayList<>();
        onServer(() -> {
            Bukkit.getMessenger().registerIncomingPluginChannel(plugin, "magnetite:test",
                    (channel, player, message) -> received.add(message));
            Bukkit.getMessenger().registerOutgoingPluginChannel(plugin, "magnetite:test");
            return null;
        });
        runTicks(1);
        assertEquals(3, flags.get(JAVA_BYTE, EventKind.PLUGIN_MESSAGE.index()));
        payload(kai, "minecraft:register", "magnetite:test\0other:chan".getBytes(StandardCharsets.UTF_8));
        payload(kai, "magnetite:test", new byte[] {1, 2, 3});
        Player kaiPlayer = Bukkit.getPlayerExact("Kai");
        assertNotNull(kaiPlayer);
        assertEquals(java.util.Set.of("magnetite:test", "other:chan"), kaiPlayer.getListeningPluginChannels());
        assertEquals(1, received.size());
        assertArrayEquals(new byte[] {1, 2, 3}, received.getFirst());
        onServer(() -> {
            kaiPlayer.sendPluginMessage(plugin, "magnetite:test", new byte[] {9});
            return null;
        });
        FakeRust.Payload sent = FakeRust.PAYLOADS.getLast();
        assertEquals("magnetite:test", sent.channel());
        assertArrayEquals(new byte[] {9}, sent.data());

        long refreshes = FakeRust.COMMAND_REFRESHES.get();
        onServer(() -> {
            kaiPlayer.updateCommands();
            return null;
        });
        assertEquals(refreshes + 1, FakeRust.COMMAND_REFRESHES.get(), "updateCommands asks Rust for a new tree");

        FakeRust.PLAYERS.remove(kai);
        FakeRust.PLAYERS.remove(eve);
        call(upQuit, kai);
        assertNull(Bukkit.getPlayerExact("Kai"));
    }

    @Test
    @Order(6)
    void version1TablesStillBind() throws Exception {
        MemorySegment old = ARENA.allocate(NativeTable.V1_TABLE_SIZE, 8);
        old.set(JAVA_INT, 0, 1);
        old.set(JAVA_INT, 4, NativeTable.V1_TABLE_SIZE);
        for (Slot slot : Slot.values()) {
            if (slot.since() == 1 && slot.kind() == Kind.DOWNCALL) {
                old.set(JAVA_LONG, slot.offset(), table.get(JAVA_LONG, slot.offset()));
            }
        }
        MemorySegment oldFlags = ARENA.allocate(EventKind.V1_KINDS);
        old.set(JAVA_LONG, Slot.EVENT_FLAGS.offset(), oldFlags.address());
        old.set(JAVA_LONG, Slot.EVENT_KINDS.offset(), EventKind.V1_KINDS);
        NativeTable bound = NativeTable.bind(old.address());
        assertEquals(1, bound.version());
        assertFalse(bound.has(Slot.PLAYER_STATE));
        assertNull(bound.downcallOrNull(Slot.PLAYER_STATE));
        assertNotNull(bound.downcallOrNull(Slot.PLAYER_NAME));
        assertEquals(EventKind.V1_KINDS, bound.eventFlags().kindCount());
    }

    @Test
    @Order(7)
    void timerTicksEveryTwentyTicks() throws Exception {
        runTicks(40);
        assertEquals(1, text(upCommand, STEVE, "mt timer"));
        assertEquals("timer 2", lastMessage(STEVE));
    }

    @Test
    @Order(8)
    void asyncTaskUsesCallSyncMethod() throws Exception {
        assertEquals(1, text(upCommand, STEVE, "mt async"));
        long deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(10);
        while (plainMessages(STEVE).stream().noneMatch(m -> m.startsWith("async")) && System.nanoTime() < deadline) {
            runTicks(1);
            Thread.sleep(5);
        }
        assertEquals("async ok 2 Server thread", lastMessage(STEVE));
    }

    @Test
    @Order(9)
    void foliaSchedulersRunOnTheServerThread() throws Exception {
        Plugin plugin = Bukkit.getPluginManager().getPlugin("MagnetiteTest");
        assertNotNull(plugin);
        AtomicReference<String> global = new AtomicReference<>();
        AtomicReference<String> entity = new AtomicReference<>();
        AtomicReference<String> async = new AtomicReference<>();
        Player steve = Bukkit.getPlayerExact("Steve");
        assertNotNull(steve);
        onServer(() -> {
            Bukkit.getGlobalRegionScheduler().run(plugin, task -> global.set(Thread.currentThread().getName()));
            steve.getScheduler().run(plugin, task -> entity.set(Thread.currentThread().getName()), null);
            Bukkit.getAsyncScheduler().runNow(plugin, task -> async.set(Thread.currentThread().getName()));
            return null;
        });
        runTicks(1);
        assertEquals(ServerThread.NAME, global.get());
        assertEquals(ServerThread.NAME, entity.get());
        long deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(5);
        while (async.get() == null && System.nanoTime() < deadline) {
            Thread.sleep(5);
        }
        assertNotNull(async.get());
        assertNotEquals(ServerThread.NAME, async.get());
    }

    @Test
    @Order(10)
    void benchmarks() throws Exception {
        assertEquals(1, text(upCommand, STEVE, "mt bench"));
        String bench = lastMessage(STEVE);
        assertTrue(bench.startsWith("bench "), bench);
        double perCall = Double.parseDouble(bench.substring(6));
        assertTrue(perCall > 0, bench);

        int calls = 100_000;
        long elapsed = onServer(() -> {
            long start = System.nanoTime();
            for (int i = 0; i < calls; i++) {
                try {
                    upNoop.invokeExact();
                } catch (Throwable t) {
                    throw new IllegalStateException(t);
                }
            }
            return System.nanoTime() - start;
        });
        System.out.printf(Locale.ROOT, "harness bench, plugin getCurrentTick %.1f ns, up_noop %.1f ns%n",
                perCall, elapsed / (double) calls);
    }

    @Test
    @Order(11)
    void quitBroadcastsAndRetiresThePlayer() throws Exception {
        Player alex = Bukkit.getPlayerExact("Alex");
        Player steve = Bukkit.getPlayerExact("Steve");
        assertNotNull(alex);
        assertNotNull(steve);
        Plugin plugin = Bukkit.getPluginManager().getPlugin("MagnetiteTest");
        assertNotNull(plugin);
        AtomicBoolean retired = new AtomicBoolean();
        onServer(() -> {
            steve.getScheduler().run(plugin, task -> { }, () -> retired.set(true));
            return null;
        });

        call(upQuit, ALEX);
        assertEquals("Alex left the game", plain(FakeRust.BROADCASTS.getLast()));
        assertNull(Bukkit.getPlayerExact("Alex"));
        assertFalse(alex.isOnline());
        assertEquals(1, Bukkit.getOnlinePlayers().size());

        FakeRust.PLAYERS.remove(STEVE);
        call(upQuit, STEVE);
        assertTrue(retired.get(), "entity tasks are retired on quit");
        assertTrue(Bukkit.getOnlinePlayers().isEmpty());
    }

    @Test
    @Order(12)
    @SuppressWarnings({"deprecation", "removal"})
    void apiShapesPluginsDependOn() throws Exception {
        assertEquals("org.bukkit.craftbukkit.CraftServer", Bukkit.getServer().getClass().getName());
        assertTrue(Bukkit.getPluginManager() instanceof org.bukkit.plugin.SimplePluginManager);
        assertEquals(5136, Bukkit.getUnsafe().getDataVersion());
        assertTrue(Material.DIAMOND_SWORD.isItem());
        assertFalse(Material.WATER.isItem(), "water is a block only");
        assertTrue(Material.STONE.isBlock());
        assertEquals(1, Material.DIAMOND_SWORD.getMaxStackSize());
        assertEquals(16, Material.ENDER_PEARL.getMaxStackSize());
        assertNotNull(Registry.ENCHANTMENT.get(NamespacedKey.minecraft("sharpness")));
        assertNull(Registry.ENCHANTMENT.get(NamespacedKey.minecraft("not_an_enchantment")));
        assertTrue(Registry.SOUND_EVENT.stream().findAny().isPresent());

        ItemStack stack = new ItemStack(Material.STONE, 5);
        ItemMeta meta = stack.getItemMeta();
        meta.displayName(Component.text("Rock"));
        stack.setItemMeta(meta);
        ItemStack copy = stack.clone();
        assertEquals(5, copy.getAmount());
        assertEquals("Rock", PlainTextComponentSerializer.plainText().serialize(copy.getItemMeta().displayName()));
        assertTrue(stack.isSimilar(copy));

        Scoreboard board = Bukkit.getScoreboardManager().getNewScoreboard();
        board.registerNewTeam("red").addEntry("Steve");
        assertEquals("red", board.getEntryTeam("Steve").getName());
        assertEquals("Steve", Bukkit.getOfflinePlayer(STEVE_UUID).getName(), "accounts remember players after quit");
    }

    @Test
    @Order(6)
    void builtInCommandsLikePaper() throws Exception {
        Dispatcher dispatcher = ((MagnetiteServer) Bukkit.getServer()).dispatcher();
        Player steve = Bukkit.getPlayerExact("Steve");
        assertNotNull(steve);
        java.util.Map<String, org.bukkit.command.Command> known = Bukkit.getCommandMap().getKnownCommands();
        for (String label : List.of("version", "ver", "about", "bukkit:version", "plugins", "pl", "bukkit:pl", "help", "?",
                "bukkit:help", "paper", "paper:paper", "mspt", "paper:mspt", "callback", "paper:callback", "restart",
                "spigot:restart", "timings", "bukkit:reload", "bukkit:rl", "icanhasbukkit", "mtbrig", "magnetitetest:mtbrig")) {
            assertTrue(known.containsKey(label), label);
        }
        assertFalse(known.containsKey("reload"), "plain reload stays the vanilla data pack reload");

        List<String> visible = List.of(onServer(() -> dispatcher.commandsFor(STEVE)).split("\n"));
        assertTrue(visible.containsAll(List.of("pl", "plugins", "version", "help", "icanhasbukkit", "mtbrig")), visible.toString());
        assertFalse(visible.contains("mspt") || visible.contains("paper") || visible.contains("restart")
                || visible.contains("bukkit:reload"), "operator commands are hidden " + visible);

        int before = FakeRust.messages(STEVE).size();
        assertEquals(1, text(upCommand, STEVE, "pl"));
        List<String> lines = plainMessages(STEVE).subList(before, FakeRust.messages(STEVE).size());
        assertEquals(List.of("\u2139 Server Plugins (3):", "Bukkit Plugins (3):",
                " - AdapterBase, ExtAdapter, MagnetiteTest"), lines);

        before = FakeRust.messages(STEVE).size();
        assertEquals(1, text(upCommand, STEVE, "version MagnetiteTest"));
        lines = plainMessages(STEVE).subList(before, FakeRust.messages(STEVE).size());
        assertTrue(lines.getFirst().startsWith("MagnetiteTest version "), lines.toString());
        assertTrue(lines.contains("Exercises the Magnetite plugin bridge."), lines.toString());

        before = FakeRust.messages(STEVE).size();
        assertEquals(1, text(upCommand, STEVE, "ver"));
        long deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(10);
        int from = before;
        // The version line arrives from another thread, so the list is read once per check.
        while (plainMessages(STEVE).stream().skip(from)
                .noneMatch(m -> m.startsWith("This server is running")) && System.nanoTime() < deadline) {
            Thread.sleep(10);
        }
        List<String> all = plainMessages(STEVE);
        lines = all.subList(before, all.size());
        String version = lines.stream().filter(m -> m.startsWith("This server is running")).findFirst().orElse("");
        assertTrue(version.startsWith("This server is running Magnetite version 26.4-"), lines.toString());
        assertTrue(version.contains("You are running a development version"), version);
        assertFalse(version.contains("without access to version information"), version);

        before = FakeRust.messages(STEVE).size();
        assertEquals(1, text(upCommand, STEVE, "help"));
        lines = plainMessages(STEVE).subList(before, FakeRust.messages(STEVE).size());
        assertTrue(lines.getFirst().startsWith("--------- Help: Index (1/"), lines.toString());
        before = FakeRust.messages(STEVE).size();
        assertEquals(1, text(upCommand, STEVE, "help pl"));
        lines = plainMessages(STEVE).subList(before, FakeRust.messages(STEVE).size());
        assertTrue(lines.getFirst().startsWith("--------- Help: /pl "), lines.toString());
        assertTrue(String.join("\n", lines).contains("Alias for /plugins"), lines.toString());

        before = FakeRust.messages(STEVE).size();
        assertEquals(1, text(upCommand, STEVE, "mspt"));
        assertEquals("You do not have permission to use this command.", lastMessage(STEVE));
        int logs = FakeRust.LOGS.size();
        int raw = FakeRust.RAW_LOGS.size();
        assertEquals(1, consoleLine("mspt"));
        assertTrue(FakeRust.LOGS.subList(logs, FakeRust.LOGS.size()).stream()
                .anyMatch(l -> l.contains("Server tick times (avg/min/max) from last 5s, 10s, 1m:")), "mspt reports");
        assertTrue(FakeRust.RAW_LOGS.subList(raw, FakeRust.RAW_LOGS.size()).stream()
                .anyMatch(l -> l.contains("\u00a76Server tick times")), "the console keeps the colors");
        logs = FakeRust.LOGS.size();
        assertEquals(1, consoleLine("bukkit:reload"));
        assertTrue(FakeRust.LOGS.subList(logs, FakeRust.LOGS.size()).stream()
                .anyMatch(l -> l.contains("Are you sure you wish to reload your server?")), "reload asks to confirm");
        logs = FakeRust.LOGS.size();
        assertEquals(1, consoleLine("timings report"));
        assertTrue(FakeRust.LOGS.subList(logs, FakeRust.LOGS.size()).stream()
                .anyMatch(l -> l.contains("The timings profiler is in no-op mode")), "timings is a no-op like Paper");

        // Completion of Bukkit commands replaces the last word, a Brigadier command gives its own range.
        assertEquals(List.of("\u00028", "MagnetiteTest"), onServer(() -> dispatcher.tabComplete(STEVE, "\u0001version Magn")));
        assertTrue(onServer(() -> dispatcher.tabComplete(STEVE, "\u0001help pl")).contains("plugins"));
        List<String> brig = onServer(() -> dispatcher.tabComplete(STEVE, "\u0001mtbrig say hel"));
        assertEquals("\u00027", brig.getFirst(), brig.toString());
        assertEquals(2, brig.size(), brig.toString());
        assertTrue(brig.get(1).startsWith("say hello\u0001") && brig.get(1).contains("greeting"), brig.toString());
        assertEquals(1, text(upCommand, STEVE, "mtbrig say hi"));
        assertEquals("mtbrig say hi", lastMessage(STEVE));

        // Without a handled async event Rust completes, a handled one answers with its tooltips.
        assertEquals(List.of("\u0003"), onServer(() -> dispatcher.tabComplete(STEVE, "mt p")));
        Plugin plugin = Bukkit.getPluginManager().getPlugin("MagnetiteTest");
        assertNotNull(plugin);
        org.bukkit.event.Listener listener = new org.bukkit.event.Listener() { };
        onServer(() -> {
            Bukkit.getPluginManager().registerEvent(com.destroystokyo.paper.event.server.AsyncTabCompleteEvent.class,
                    listener, org.bukkit.event.EventPriority.NORMAL, (l, event) -> {
                        var async = (com.destroystokyo.paper.event.server.AsyncTabCompleteEvent) event;
                        if (async.getBuffer().startsWith("/asyncdemo ")) {
                            async.completions(List.of(com.destroystokyo.paper.event.server.AsyncTabCompleteEvent.Completion
                                    .completion("alpha", Component.text("first"))));
                            async.setHandled(true);
                        }
                    }, plugin);
            return null;
        });
        try {
            List<String> async = onServer(() -> dispatcher.tabComplete(STEVE, "asyncdemo a"));
            assertEquals("\u000210", async.getFirst(), async.toString());
            assertTrue(async.get(1).startsWith("alpha\u0001") && async.get(1).contains("first"), async.toString());
            assertEquals(List.of("\u0003"), onServer(() -> dispatcher.tabComplete(STEVE, "other a")));
        } finally {
            org.bukkit.event.HandlerList.unregisterAll(listener);
        }
    }

    @Test
    @Order(6)
    void vanillaCommandsFollowPermissions() throws Exception {
        Dispatcher dispatcher = ((MagnetiteServer) Bukkit.getServer()).dispatcher();
        Player steve = Bukkit.getPlayerExact("Steve");
        assertNotNull(steve);
        Plugin plugin = Bukkit.getPluginManager().getPlugin("MagnetiteTest");
        assertNotNull(plugin);
        int vanilla = dev.magnetite.bridge.command.VanillaCommands.GATE_VANILLA;
        dev.magnetite.bridge.command.VanillaCommands.set(List.of(
                new dev.magnetite.bridge.command.VanillaCommands.Root("gamemode", vanilla, 2, "minecraft.command.gamemode"),
                new dev.magnetite.bridge.command.VanillaCommands.Root("msg", vanilla, 0, "minecraft.command.msg"),
                new dev.magnetite.bridge.command.VanillaCommands.Root("minecraft:msg", vanilla, 0, "minecraft.command.msg"),
                new dev.magnetite.bridge.command.VanillaCommands.Root("help", vanilla, 0, "minecraft.command.help"),
                new dev.magnetite.bridge.command.VanillaCommands.Root("tps",
                        dev.magnetite.bridge.command.VanillaCommands.GATE_PERMISSION, 0, "bukkit.command.tps")));
        org.bukkit.event.Listener listener = new org.bukkit.event.Listener() { };
        try {
            onServer(() -> {
                dev.magnetite.bridge.command.VanillaCommands.registerPermissions();
                return null;
            });
            List<String> lines = List.of(onServer(() -> dispatcher.commandsFor(STEVE)).split("\n"));
            assertEquals("\u0003", lines.getLast(), lines.toString());
            assertTrue(lines.containsAll(List.of("\u0001msg", "\u0002msg", "\u0001minecraft:msg", "\u0002minecraft:msg")),
                    lines.toString());
            assertFalse(lines.contains("\u0001gamemode") || lines.contains("\u0002gamemode"), "level two needs op");
            assertFalse(lines.contains("\u0002tps"), "tps needs its permission");
            assertFalse(lines.contains("\u0002help"), "the Bukkit help shadows the vanilla one");
            assertTrue(lines.contains("help"));

            // A plugin grant shows a vanilla command to a non operator and asks Rust for a new tree.
            long refreshes = FakeRust.COMMAND_REFRESHES.get();
            assertEquals(1, text(upCommand, STEVE, "mt grant Steve minecraft.command.gamemode"));
            assertEquals("grant minecraft.command.gamemode true true", lastMessage(STEVE));
            assertTrue(FakeRust.COMMAND_REFRESHES.get() > refreshes, "recalculatePermissions refreshes the tree");
            lines = List.of(onServer(() -> dispatcher.commandsFor(STEVE)).split("\n"));
            assertTrue(lines.contains("\u0001gamemode") && lines.contains("\u0002gamemode"), lines.toString());

            // PlayerCommandSendEvent hides a command, which stays usable.
            onServer(() -> {
                Bukkit.getPluginManager().registerEvent(org.bukkit.event.player.PlayerCommandSendEvent.class, listener,
                        org.bukkit.event.EventPriority.NORMAL,
                        (l, event) -> ((org.bukkit.event.player.PlayerCommandSendEvent) event).getCommands().remove("msg"),
                        plugin);
                return null;
            });
            lines = List.of(onServer(() -> dispatcher.commandsFor(STEVE)).split("\n"));
            assertFalse(lines.contains("\u0001msg"), lines.toString());
            assertTrue(lines.contains("\u0002msg"), lines.toString());

            assertEquals(1, text(upCommand, STEVE, "mt grant Steve minecraft.command.gamemode false"));
            lines = List.of(onServer(() -> dispatcher.commandsFor(STEVE)).split("\n"));
            assertFalse(lines.contains("\u0002gamemode"), lines.toString());
        } finally {
            org.bukkit.event.HandlerList.unregisterAll(listener);
            dev.magnetite.bridge.command.VanillaCommands.set(List.of());
        }
    }

    @Test
    @Order(12)
    void reloadBringsPluginsBack() throws Exception {
        assertFalse(((MagnetiteServer) Bukkit.getServer()).blocksPluginReloading());
        onServer(() -> {
            Bukkit.reload();
            return null;
        });
        Plugin plugin = Bukkit.getPluginManager().getPlugin("MagnetiteTest");
        assertNotNull(plugin);
        assertTrue(plugin.isEnabled());
        java.util.Map<String, org.bukkit.command.Command> known = Bukkit.getCommandMap().getKnownCommands();
        for (String label : List.of("mt", "mtbrig", "version", "pl", "help", "paper", "bukkit:reload")) {
            assertTrue(known.containsKey(label), label);
        }
        assertEquals(1, ((MagnetiteServer) Bukkit.getServer()).reloadCount());
    }

    @Test
    @Order(13)
    void shutdownDisablesPlugins() throws Exception {
        onServer(() -> {
            invoke(upShutdown);
            return null;
        });
        assertTrue(logged("[MagnetiteTest] MagnetiteTest disabled"));
        Plugin plugin = Bukkit.getPluginManager().getPlugin("MagnetiteTest");
        assertNotNull(plugin);
        assertFalse(plugin.isEnabled());
        assertArrayEquals(new byte[EventKind.values().length], flags.toArray(JAVA_BYTE));
        assertFalse(logged("THREAD VIOLATION"), "every plugin handler ran on the Server thread");
        assertFalse(logged("Unhandled exception"), "no upcall threw");
    }

    @Test
    @Order(6)
    @SuppressWarnings({"deprecation", "removal"})
    void playerStateAndClientInfoComeFromRust() throws Exception {
        Player steve = Bukkit.getPlayerExact("Steve");
        Plugin plugin = Bukkit.getPluginManager().getPlugin("MagnetiteTest");
        assertNotNull(steve);
        assertNotNull(plugin);
        List<GameMode> changes = new java.util.concurrent.CopyOnWriteArrayList<>();
        onServer(() -> {
            Bukkit.getPluginManager().registerEvent(PlayerGameModeChangeEvent.class, new org.bukkit.event.Listener() { },
                    org.bukkit.event.EventPriority.NORMAL, (listener, event) -> {
                        var change = (PlayerGameModeChangeEvent) event;
                        changes.add(change.getNewGameMode());
                        change.setCancelled(change.getNewGameMode() == GameMode.ADVENTURE);
                    }, plugin);
            return null;
        });
        assertEquals(GameMode.SURVIVAL, steve.getGameMode());
        assertNull(steve.getPreviousGameMode());
        onServer(() -> {
            steve.setGameMode(GameMode.CREATIVE);
            steve.setGameMode(GameMode.ADVENTURE);
            return null;
        });
        assertEquals(List.of(GameMode.CREATIVE, GameMode.ADVENTURE), changes, "the event fires, adventure is cancelled");
        assertEquals(1, FakeRust.STATES.get(STEVE)[Abi.STATE_GAME_MODE]);
        assertEquals(GameMode.CREATIVE, steve.getGameMode());
        assertEquals(GameMode.SURVIVAL, steve.getPreviousGameMode());

        assertEquals(20.0, steve.getHealth());
        steve.setHealth(10);
        assertEquals(10.0, Double.longBitsToDouble(FakeRust.STATES.get(STEVE)[Abi.STATE_HEALTH]));
        assertEquals(10.0, steve.getHealth());
        assertThrows(IllegalArgumentException.class, () -> steve.setHealth(30), "max health comes from Rust");
        steve.setFoodLevel(5);
        assertEquals(5, steve.getFoodLevel());
        assertEquals(5.0f, steve.getSaturation());

        assertEquals(0.2f, steve.getWalkSpeed(), "Bukkit speeds are double the vanilla ones");
        assertEquals(0.1f, steve.getFlySpeed());
        steve.setWalkSpeed(0.4f);
        assertEquals(0.2, Double.longBitsToDouble(FakeRust.STATES.get(STEVE)[Abi.STATE_WALK_SPEED]), 1e-6);
        assertEquals(0.4f, steve.getWalkSpeed(), 1e-6);

        assertTrue(steve.isOnGround());
        assertFalse(steve.isSneaking());
        assertFalse(steve.isSprinting());
        steve.setAllowFlight(true);
        steve.setFlying(true);
        assertEquals(Abi.FLAG_ALLOW_FLIGHT | Abi.FLAG_FLYING, FakeRust.STATES.get(STEVE)[Abi.STATE_FLAGS]);
        assertTrue(steve.isFlying());
        steve.setAllowFlight(false);
        assertFalse(steve.isFlying(), "taking flight away lands the player");
        assertThrows(IllegalArgumentException.class, () -> steve.setFlying(true));

        steve.giveExp(10);
        assertEquals(1, steve.getLevel());
        assertEquals(10, steve.getTotalExperience());
        assertEquals(3 / 9f, steve.getExp(), 1e-5);
        assertEquals(10, steve.getClientViewDistance());
        assertEquals(0, steve.getPing());

        assertEquals(new java.net.InetSocketAddress(java.net.InetAddress.getByAddress(new byte[] {127, 0, 0, 1}), 25565),
                steve.getAddress());
        assertEquals("en_gb", steve.getLocale());
        assertEquals(Locale.UK, steve.locale());
        assertEquals("vanilla", steve.getClientBrandName());
        java.net.InetSocketAddress host = steve.getVirtualHost();
        assertNotNull(host);
        assertEquals("play.example.net", host.getHostString());
        assertEquals(25565, host.getPort());

        onServer(() -> {
            PlayerGameModeChangeEvent.getHandlerList().unregister(plugin);
            return null;
        });
        FakeRust.STATES.remove(STEVE);
    }

    @Test
    @Order(6)
    @SuppressWarnings({"deprecation", "removal"})
    void operatorsAndAccountListsGoThroughRust() throws Exception {
        Player steve = Bukkit.getPlayerExact("Steve");
        assertNotNull(steve);
        Dispatcher dispatcher = ((MagnetiteServer) Bukkit.getServer()).dispatcher();
        String admin = org.bukkit.Server.BROADCAST_CHANNEL_ADMINISTRATIVE;
        assertFalse(steve.isOp());
        assertTrue(onServer(() -> {
            steve.setOp(true);
            return steve.hasPermission(admin);
        }));
        assertEquals(4, FakeRust.OPS.get(STEVE_UUID), "the op level comes from server.properties");
        onServer(() -> {
            steve.setOp(false);
            return null;
        });
        assertNull(FakeRust.OPS.get(STEVE_UUID));

        // Rust ops a player on its own, then asks for the command list.
        FakeRust.OPS.put(STEVE_UUID, 4);
        assertTrue(List.of(onServer(() -> dispatcher.commandsFor(STEVE)).split("\n")).contains("mtadmin"));
        assertTrue(onServer(() -> steve.hasPermission(admin)), "cached op defaults were recalculated");
        FakeRust.OPS.remove(STEVE_UUID);
        assertFalse(List.of(onServer(() -> dispatcher.commandsFor(STEVE)).split("\n")).contains("mtadmin"));

        // Offline accounts use the account lists.
        UUID wendyId = UUID.fromString("00000000-0000-0000-0000-0000000000aa");
        org.bukkit.OfflinePlayer wendy = Bukkit.getOfflinePlayer(wendyId);
        wendy.setOp(true);
        assertTrue(wendy.isOp());
        assertTrue(Bukkit.getOperators().contains(wendy));
        wendy.setOp(false);
        assertFalse(wendy.isOp());
        wendy.setWhitelisted(true);
        assertEquals(wendyId.toString(), FakeRust.LISTS.get(Abi.LIST_WHITELIST).getFirst()[0]);
        assertTrue(wendy.isWhitelisted());
        assertTrue(Bukkit.getWhitelistedPlayers().contains(wendy));
        wendy.setWhitelisted(false);
        assertFalse(wendy.isWhitelisted());

        org.bukkit.ban.ProfileBanList bans = Bukkit.getBanList(org.bukkit.BanList.Type.PROFILE);
        bans.addBan(Bukkit.createProfile(wendyId, "Wendy"), "griefing", (java.util.Date) null, "test");
        String[] record = FakeRust.LISTS.get(Abi.LIST_BANNED_PLAYERS).getFirst();
        assertEquals(List.of(wendyId.toString(), "Wendy", "griefing", "test", "forever"),
                List.of(record[0], record[1], record[4], record[3], record[6]));
        assertTrue(wendy.isBanned());
        assertTrue(Bukkit.getBannedPlayers().contains(wendy));
        org.bukkit.BanEntry<?> entry = bans.getBanEntry(Bukkit.createProfile(wendyId, "Wendy"));
        assertNotNull(entry);
        assertEquals("griefing", entry.getReason());
        assertNull(entry.getExpiration());
        bans.pardon(Bukkit.createProfile(wendyId, "Wendy"));
        assertFalse(wendy.isBanned());
        bans.addBan(Bukkit.createProfile(wendyId, "Wendy"), "old", new java.util.Date(1000), null);
        assertFalse(wendy.isBanned(), "an expired ban is not in force");
        bans.pardon(Bukkit.createProfile(wendyId, "Wendy"));

        Bukkit.banIP("10.0.0.9");
        assertEquals(java.util.Set.of("10.0.0.9"), Bukkit.getIPBans());
        assertTrue(Bukkit.getBanList(io.papermc.paper.ban.BanListType.IP)
                .isBanned(java.net.InetAddress.getByAddress(new byte[] {10, 0, 0, 9})));
        Bukkit.unbanIP("10.0.0.9");
        assertTrue(Bukkit.getIPBans().isEmpty());
    }

    @Test
    @Order(6)
    @SuppressWarnings({"deprecation", "removal"})
    void titlesTabListAndBossBarsGoThroughRust() throws Exception {
        Player steve = Bukkit.getPlayerExact("Steve");
        assertNotNull(steve);
        int start = FakeRust.UI.size();
        steve.sendActionBar(Component.text("bar"));
        steve.showTitle(net.kyori.adventure.title.Title.title(Component.text("T"), Component.text("S"),
                net.kyori.adventure.title.Title.Times.times(java.time.Duration.ofSeconds(1), java.time.Duration.ofSeconds(2),
                        java.time.Duration.ofSeconds(3))));
        steve.sendTitle("a", "b");
        steve.clearTitle();
        steve.resetTitle();
        steve.spigot().sendMessage(net.md_5.bungee.api.ChatMessageType.ACTION_BAR,
                new net.md_5.bungee.api.chat.TextComponent("spigot"));
        steve.setPlayerListHeaderFooter("head", "foot");
        steve.playerListName(Component.text("Stevie"));
        steve.playerListName(null);
        List<FakeRust.Ui> sent = ui(start, STEVE);
        assertEquals(List.of(Abi.UI_ACTION_BAR, Abi.UI_TIMES, Abi.UI_SUBTITLE, Abi.UI_TITLE, Abi.UI_TIMES,
                Abi.UI_SUBTITLE, Abi.UI_TITLE, Abi.UI_CLEAR, Abi.UI_RESET, Abi.UI_ACTION_BAR, Abi.UI_HEADER,
                Abi.UI_FOOTER, Abi.UI_LIST_NAME, Abi.UI_LIST_NAME), sent.stream().map(FakeRust.Ui::kind).toList());
        assertEquals("bar", plain(sent.get(0).text()));
        Wire.Reader times = new Wire.Reader(sent.get(1).data());
        assertEquals(List.of(20, 40, 60), List.of(times.i32(), times.i32(), times.i32()));
        assertEquals("S", plain(sent.get(2).text()));
        assertEquals("T", plain(sent.get(3).text()));
        assertEquals("b", plain(sent.get(5).text()));
        assertEquals("a", plain(sent.get(6).text()));
        assertEquals(0, sent.get(7).data().length);
        assertEquals("spigot", plain(sent.get(9).text()));
        assertEquals("head", plain(sent.get(10).text()));
        assertEquals("foot", plain(sent.get(11).text()));
        assertEquals("Stevie", plain(sent.get(12).text()));
        assertEquals(0, sent.get(13).data().length, "a null list name resets it");
        assertEquals("head", steve.getPlayerListHeader());

        net.kyori.adventure.bossbar.BossBar bar = net.kyori.adventure.bossbar.BossBar.bossBar(Component.text("Boss"),
                0.5f, net.kyori.adventure.bossbar.BossBar.Color.RED, net.kyori.adventure.bossbar.BossBar.Overlay.NOTCHED_10);
        start = FakeRust.UI.size();
        steve.showBossBar(bar);
        bar.progress(0.25f);
        bar.name(Component.text("Boss 2"));
        bar.color(net.kyori.adventure.bossbar.BossBar.Color.BLUE);
        bar.addFlag(net.kyori.adventure.bossbar.BossBar.Flag.DARKEN_SCREEN);
        assertTrue(steve.activeBossBars().iterator().hasNext());
        steve.hideBossBar(bar);
        bar.progress(0.1f);
        sent = ui(start, STEVE);
        assertEquals(6, sent.size(), "nothing follows the hide");
        Wire.Reader add = new Wire.Reader(sent.get(0).data());
        long most = add.i64();
        long least = add.i64();
        assertEquals(Abi.BAR_ADD, add.i32());
        assertEquals(0.5f, Float.intBitsToFloat(add.i32()));
        assertEquals(List.of(2, 2, 0), List.of(add.i32(), add.i32(), add.i32()), "red, notched 10, no flags");
        assertEquals("Boss", plain(add.text()));
        List<Integer> ops = new java.util.ArrayList<>();
        for (FakeRust.Ui update : sent) {
            Wire.Reader r = new Wire.Reader(update.data());
            assertEquals(most, r.i64(), "one bar keeps one id");
            assertEquals(least, r.i64());
            ops.add(r.i32());
        }
        assertEquals(List.of(Abi.BAR_ADD, Abi.BAR_PROGRESS, Abi.BAR_NAME, Abi.BAR_STYLE, Abi.BAR_FLAGS, Abi.BAR_REMOVE), ops);
        assertFalse(steve.activeBossBars().iterator().hasNext());

        start = FakeRust.UI.size();
        org.bukkit.boss.BossBar bukkitBar = Bukkit.createBossBar("Old", org.bukkit.boss.BarColor.PINK,
                org.bukkit.boss.BarStyle.SOLID);
        bukkitBar.addPlayer(steve);
        bukkitBar.setProgress(0.5);
        bukkitBar.removeAll();
        assertEquals(3, ui(start, STEVE).size());
        assertTrue(bukkitBar.getPlayers().isEmpty());

        assertEquals(1, text(upCommand, STEVE, "mt title"));
        assertTrue(ui(start, STEVE).stream().anyMatch(u -> u.kind() == Abi.UI_TITLE && plain(u.text()).equals("MT title")));
    }

    @Test
    @Order(6)
    @SuppressWarnings({"deprecation", "removal"})
    void resourcePacksLinksAndReportDetailsGoThroughRust() throws Exception {
        Player steve = Bukkit.getPlayerExact("Steve");
        assertNotNull(steve);
        int start = FakeRust.UI.size();
        byte[] hash = new byte[20];
        hash[19] = 0x2a;
        steve.setResourcePack("https://example.com/a.zip", hash, "\u00A7aPlease", true);
        java.util.UUID extra = java.util.UUID.randomUUID();
        steve.addResourcePack(extra, "https://example.com/b.zip", null, null, false);
        steve.removeResourcePack(extra);
        java.util.List<org.bukkit.event.player.PlayerResourcePackStatusEvent.Status> heard = new java.util.ArrayList<>();
        java.util.UUID adventure = java.util.UUID.randomUUID();
        steve.sendResourcePacks(net.kyori.adventure.resource.ResourcePackRequest.resourcePackRequest()
                .packs(net.kyori.adventure.resource.ResourcePackInfo.resourcePackInfo(adventure,
                        java.net.URI.create("https://example.com/c.zip"), "abc"))
                .replace(false)
                .callback((id, status, audience) -> heard.add(
                        org.bukkit.event.player.PlayerResourcePackStatusEvent.Status.valueOf(status.name()))));
        steve.clearResourcePacks();
        List<FakeRust.Ui> sent = ui(start, STEVE);
        assertEquals(List.of(Abi.UI_PACK_POP, Abi.UI_PACK_PUSH, Abi.UI_PACK_PUSH, Abi.UI_PACK_POP, Abi.UI_PACK_PUSH,
                Abi.UI_PACK_POP), sent.stream().map(FakeRust.Ui::kind).toList());
        assertEquals(0, new Wire.Reader(sent.get(0).data()).i32(), "a set pack replaces the others");
        Wire.Reader push = new Wire.Reader(sent.get(1).data());
        java.util.UUID first = new java.util.UUID(push.i64(), push.i64());
        assertEquals(java.util.UUID.nameUUIDFromBytes("https://example.com/a.zip".getBytes(StandardCharsets.UTF_8)), first);
        assertEquals("https://example.com/a.zip", push.text());
        assertEquals("000000000000000000000000000000000000002a", push.text());
        assertEquals(1, push.i32());
        assertEquals("Please", plain(push.text()));
        Wire.Reader pop = new Wire.Reader(sent.get(3).data());
        assertEquals(1, pop.i32());
        assertEquals(extra, new java.util.UUID(pop.i64(), pop.i64()));
        assertThrows(IllegalArgumentException.class, () -> steve.setResourcePack("https://x", new byte[3]));

        // The answer of the client runs the callback, which stays until the answer is final.
        dev.magnetite.bridge.entity.MagnetitePlayer p = (dev.magnetite.bridge.entity.MagnetitePlayer) steve;
        assertNull(steve.getResourcePackStatus());
        p.packAnswer(adventure, 3);
        p.packAnswer(adventure, 0);
        p.packAnswer(adventure, 0);
        assertEquals(List.of(org.bukkit.event.player.PlayerResourcePackStatusEvent.Status.ACCEPTED,
                org.bukkit.event.player.PlayerResourcePackStatusEvent.Status.SUCCESSFULLY_LOADED), heard);
        assertTrue(steve.hasResourcePack());

        // Server links start from server.properties, copies are detached and changes reach Rust.
        org.bukkit.ServerLinks links = Bukkit.getServerLinks();
        org.bukkit.ServerLinks copy = links.copy();
        start = FakeRust.UI.size();
        links.addLink(Component.text("Shop"), java.net.URI.create("https://example.com/shop"));
        links.setLink(org.bukkit.ServerLinks.Type.WEBSITE, java.net.URI.create("https://example.com"));
        links.setLink(org.bukkit.ServerLinks.Type.WEBSITE, java.net.URI.create("https://example.org"));
        assertEquals(copy.getLinks().size() + 2, links.getLinks().size());
        assertEquals("https://example.org",
                links.getLink(org.bukkit.ServerLinks.Type.WEBSITE).getUrl().toString());
        List<FakeRust.Ui> global = ui(start, -1);
        assertEquals(4, global.size(), "each change updates the links of joining players");
        Wire.Reader all = new Wire.Reader(global.get(3).data());
        int count = all.i32();
        assertEquals(links.getLinks().size(), count);
        for (int i = 0; i < count - 2; i++) {
            all.i32();
            all.text();
            all.text();
        }
        assertEquals(-1, all.i32());
        assertEquals("Shop", plain(all.text()));
        assertEquals("https://example.com/shop", all.text());
        assertEquals(org.bukkit.ServerLinks.Type.WEBSITE.ordinal(), all.i32());
        assertTrue(links.removeLink(links.getLink(org.bukkit.ServerLinks.Type.WEBSITE)));

        start = FakeRust.UI.size();
        steve.sendLinks(copy);
        steve.getConnection().sendReportDetails(java.util.Map.of("pack", "v2"));
        sent = ui(start, STEVE);
        assertEquals(List.of(Abi.UI_LINKS, Abi.UI_REPORT_DETAILS), sent.stream().map(FakeRust.Ui::kind).toList());
        Wire.Reader details = new Wire.Reader(sent.get(1).data());
        assertEquals(1, details.i32());
        assertEquals("pack", details.text());
        assertEquals("v2", details.text());
    }

    @Test
    @Order(6)
    @SuppressWarnings({"deprecation", "removal"})
    void inventoriesMirrorRustContainers() throws Exception {
        Player steve = Bukkit.getPlayerExact("Steve");
        assertNotNull(steve);
        byte[][] slots = FakeRust.CONTAINERS.computeIfAbsent(STEVE + ":0", k -> {
            byte[][] empty = new byte[41][];
            java.util.Arrays.fill(empty, new byte[0]);
            return empty;
        });
        // Five stone with one opaque component the bridge never decodes.
        byte[] stone = {5, 1, 1, 0, 9, 9, 9};
        slots[0] = stone;
        org.bukkit.inventory.PlayerInventory inventory = steve.getInventory();
        ItemStack first = inventory.getItem(0);
        assertNotNull(first);
        assertEquals(Material.STONE, first.getType());
        assertEquals(5, first.getAmount());
        assertFalse(first.isSimilar(new ItemStack(Material.STONE)), "components make stacks differ");

        inventory.setItem(1, first);
        assertArrayEquals(stone, slots[1], "an unchanged stack goes back with its components");
        first.setAmount(7);
        inventory.getItem(2);
        assertArrayEquals(new byte[] {7, 1, 1, 0, 9, 9, 9}, slots[0], "edits of a handed out stack reach Rust");

        inventory.setItem(3, new ItemStack(Material.DIAMOND_SWORD));
        assertArrayEquals(new byte[] {1, 2, 0, 0}, slots[3]);
        assertEquals(16, Material.ENDER_PEARL.getMaxStackSize(), "stack sizes come from the item registry");
        assertTrue(inventory.addItem(new ItemStack(Material.ENDER_PEARL, 20)).isEmpty());
        assertArrayEquals(new byte[] {16, 3, 0, 0}, slots[2]);
        assertArrayEquals(new byte[] {4, 3, 0, 0}, slots[4]);

        ItemStack named = new ItemStack(Material.STONE, 2);
        ItemMeta meta = named.getItemMeta();
        meta.displayName(Component.text("Rock"));
        named.setItemMeta(meta);
        inventory.setItem(5, named);
        assertArrayEquals(new byte[] {2, 1, 0, 0}, slots[5], "meta that cannot be encoded is dropped");

        slots[39] = new byte[] {1, 2, 0, 0};
        ItemStack helmet = inventory.getHelmet();
        assertNotNull(helmet);
        assertEquals(Material.DIAMOND_SWORD, helmet.getType(), "Rust changes show up, slot 39 is the helmet");

        assertEquals(0, inventory.getHeldItemSlot());
        inventory.setHeldItemSlot(4);
        assertEquals(4, FakeRust.STATES.get(STEVE)[Abi.STATE_HELD_SLOT]);
        assertEquals(Material.ENDER_PEARL, inventory.getItemInMainHand().getType());

        org.bukkit.inventory.Inventory ender = steve.getEnderChest();
        assertEquals(27, ender.getSize());
        ender.setItem(0, new ItemStack(Material.STONE, 3));
        assertArrayEquals(new byte[] {3, 1, 0, 0}, FakeRust.CONTAINERS.get(STEVE + ":1")[0]);

        inventory.clear();
        ender.clear();
        for (byte[] slot : slots) {
            assertEquals(0, slot.length);
        }
        FakeRust.STATES.remove(STEVE);
    }

    @Test
    @Order(6)
    void exactRecipeChoicesTravelWithTheirComponents() throws Exception {
        // One stone with an opaque component, as Rust hands stacks out.
        byte[] named = {1, 1, 1, 0, 9, 9, 9};
        ItemStack key = dev.magnetite.bridge.inventory.ItemCodec.decode(named);
        assertNotNull(key);
        NamespacedKey id = new NamespacedKey("magnetite_test", "exact");
        org.bukkit.inventory.ShapelessRecipe recipe =
                new org.bukkit.inventory.ShapelessRecipe(id, new ItemStack(Material.GOLD_BLOCK));
        recipe.addIngredient(org.bukkit.inventory.RecipeChoice.exactChoice(key));
        recipe.addIngredient(Material.STONE);
        var swords = Registry.ITEM.getTag(io.papermc.paper.registry.tag.TagKey.create(
                io.papermc.paper.registry.RegistryKey.ITEM, net.kyori.adventure.key.Key.key("minecraft:swords")));
        recipe.addIngredient(org.bukkit.inventory.RecipeChoice.itemType(swords));
        com.google.gson.JsonObject json = dev.magnetite.bridge.server.ServerRecipes.toJson(recipe);
        assertNotNull(json);
        com.google.gson.JsonArray list = json.getAsJsonArray("ingredients");
        assertEquals(java.util.HexFormat.of().formatHex(named),
                list.get(0).getAsJsonObject().getAsJsonArray("magnetite:exact").get(0).getAsString(),
                "an exact choice sends the whole stack");
        assertEquals("minecraft:stone", list.get(1).getAsString());
        assertEquals("#minecraft:swords", list.get(2).getAsString(), "a tag choice keeps its tag");

        // Rust describes an exact ingredient with a negated count and then the stacks.
        Wire.Writer w = new Wire.Writer().i32(1).bytes(new byte[] {1, 4, 0, 0}).text("").text("misc")
                .i32(2).i32(-1).bytes(named).i32(1).i32(1);
        org.bukkit.inventory.Recipe back = dev.magnetite.bridge.server.ServerRecipes.read(id, new Wire.Reader(w.toBytes()));
        assertTrue(back instanceof org.bukkit.inventory.ShapelessRecipe);
        List<org.bukkit.inventory.RecipeChoice> choices = ((org.bukkit.inventory.ShapelessRecipe) back).getChoiceList();
        assertEquals(2, choices.size());
        assertTrue(choices.get(0) instanceof org.bukkit.inventory.RecipeChoice.ExactChoice);
        assertTrue(choices.get(0).test(key));
        ItemStack more = key.clone();
        more.setAmount(5);
        assertTrue(choices.get(0).test(more), "the count does not matter");
        assertFalse(choices.get(0).test(new ItemStack(Material.STONE)), "a plain stone lacks the component");
        assertTrue(choices.get(1).test(new ItemStack(Material.STONE)));
    }

    @Test
    @Order(6)
    void predicateChoicesTravelByIdAndSmithingKeepsItsCopyFlag() {
        NamespacedKey id = new NamespacedKey("magnetite_test", "predicate");
        org.bukkit.inventory.RecipeChoice.PredicateChoice choice = org.bukkit.inventory.RecipeChoice.predicateChoice(
                s -> s.getAmount() > 2, new ItemStack(Material.STONE));
        org.bukkit.inventory.ShapelessRecipe recipe =
                new org.bukkit.inventory.ShapelessRecipe(id, new ItemStack(Material.GOLD_BLOCK));
        recipe.addIngredient(choice);
        com.google.gson.JsonObject json = dev.magnetite.bridge.server.ServerRecipes.toJson(recipe);
        assertNotNull(json);
        com.google.gson.JsonObject ingredient = json.getAsJsonArray("ingredients").get(0).getAsJsonObject();
        int predicate = ingredient.get("magnetite:predicate").getAsInt();
        assertEquals(1, ingredient.getAsJsonArray("magnetite:exact").size(), "the example stack for the book");
        assertTrue(dev.magnetite.bridge.server.ServerRecipes.hasPredicates());
        assertTrue(dev.magnetite.bridge.server.ServerRecipes.testPredicate(predicate, new ItemStack(Material.DIRT, 3)));
        assertFalse(dev.magnetite.bridge.server.ServerRecipes.testPredicate(predicate, new ItemStack(Material.DIRT)));
        assertFalse(dev.magnetite.bridge.server.ServerRecipes.testPredicate(-5, new ItemStack(Material.DIRT, 3)));

        // Rust describes a predicate ingredient with the lowest int, the id and the example stack.
        Wire.Writer w = new Wire.Writer().i32(1).bytes(new byte[] {1, 4, 0, 0}).text("").text("misc")
                .i32(1).i32(Integer.MIN_VALUE).i32(predicate).bytes(new byte[] {1, 1, 0, 0});
        org.bukkit.inventory.Recipe back = dev.magnetite.bridge.server.ServerRecipes.read(id, new Wire.Reader(w.toBytes()));
        assertTrue(back instanceof org.bukkit.inventory.ShapelessRecipe);
        assertTrue(((org.bukkit.inventory.ShapelessRecipe) back).getChoiceList().get(0)
                instanceof org.bukkit.inventory.RecipeChoice.PredicateChoice);

        NamespacedKey smith = new NamespacedKey("magnetite_test", "plain_smith");
        org.bukkit.inventory.SmithingTransformRecipe plain = new org.bukkit.inventory.SmithingTransformRecipe(smith,
                new ItemStack(Material.GOLD_BLOCK), new org.bukkit.inventory.RecipeChoice.MaterialChoice(Material.STONE),
                new org.bukkit.inventory.RecipeChoice.MaterialChoice(Material.STONE),
                new org.bukkit.inventory.RecipeChoice.MaterialChoice(Material.STONE), false);
        com.google.gson.JsonObject smithJson = dev.magnetite.bridge.server.ServerRecipes.toJson(plain);
        assertNotNull(smithJson);
        assertFalse(smithJson.get("magnetite:copy_components").getAsBoolean());
        // A transform description ends with the copy flag.
        Wire.Writer t = new Wire.Writer().i32(4).bytes(new byte[] {1, 4, 0, 0}).text("").text("")
                .i32(1).i32(1).i32(1).i32(1).i32(1).i32(1).i32(0);
        org.bukkit.inventory.Recipe readBack = dev.magnetite.bridge.server.ServerRecipes.read(smith,
                new Wire.Reader(t.toBytes()));
        assertTrue(readBack instanceof org.bukkit.inventory.SmithingTransformRecipe s
                && !s.willCopyDataComponents());
    }

    @Test
    @Order(6)
    @SuppressWarnings({"deprecation", "removal"})
    void scoreboardsReachTheirViewers() throws Exception {
        Player steve = Bukkit.getPlayerExact("Steve");
        assertNotNull(steve);
        Scoreboard main = Bukkit.getScoreboardManager().getMainScoreboard();
        int start = FakeRust.SCOREBOARD_SENT.size();
        org.bukkit.scoreboard.Team team = onServer(() -> {
            org.bukkit.scoreboard.Objective kills = main.registerNewObjective("kills", org.bukkit.scoreboard.Criteria.DUMMY,
                    Component.text("Kills"));
            kills.setDisplaySlot(org.bukkit.scoreboard.DisplaySlot.SIDEBAR);
            kills.getScore("Steve").setScore(5);
            org.bukkit.scoreboard.Team blue = main.registerNewTeam("blue");
            blue.addEntry("Steve");
            blue.prefix(Component.text("[B] "));
            return blue;
        });
        List<FakeRust.Ops> sent = List.copyOf(FakeRust.SCOREBOARD_SENT).subList(start, FakeRust.SCOREBOARD_SENT.size());
        assertEquals(12, sent.size(), "six changes reach both players on the main board");
        assertEquals(List.of(Abi.SB_OBJECTIVE_ADD, Abi.SB_DISPLAY, Abi.SB_SCORE_SET, Abi.SB_TEAM_ADD, Abi.SB_TEAM_JOIN,
                Abi.SB_TEAM_UPDATE), sent.stream().filter(o -> o.id() == STEVE).map(o -> opsOf(o.data()).getFirst()).toList());
        Wire.Reader add = new Wire.Reader(sent.getFirst().data());
        assertEquals(Abi.SB_OBJECTIVE_ADD, add.i32());
        assertEquals("kills", add.text());
        assertEquals("Kills", plain(add.text()));
        assertEquals(0, add.i32());
        Wire.Reader score = new Wire.Reader(sent.stream().filter(o -> opsOf(o.data()).getFirst() == Abi.SB_SCORE_SET)
                .findFirst().orElseThrow().data());
        score.i32();
        assertEquals(List.of("Steve", "kills"), List.of(score.text(), score.text()));
        assertEquals(5, score.i32());

        // A private board replaces the main one for Steve only.
        Scoreboard own = Bukkit.getScoreboardManager().getNewScoreboard();
        own.registerNewObjective("own", org.bukkit.scoreboard.Criteria.DUMMY, Component.text("Own"));
        start = FakeRust.SCOREBOARD_SENT.size();
        onServer(() -> {
            steve.setScoreboard(own);
            main.getObjective("kills").getScore("Alex").setScore(1);
            return null;
        });
        sent = List.copyOf(FakeRust.SCOREBOARD_SENT).subList(start, FakeRust.SCOREBOARD_SENT.size());
        assertEquals(List.of(STEVE, STEVE, ALEX), sent.stream().map(FakeRust.Ops::id).toList());
        assertEquals(List.of(Abi.SB_OBJECTIVE_REMOVE, Abi.SB_TEAM_REMOVE), opsOf(sent.get(0).data()));
        assertEquals(List.of(Abi.SB_OBJECTIVE_ADD), opsOf(sent.get(1).data()));

        start = FakeRust.SCOREBOARD_SENT.size();
        onServer(() -> {
            steve.setScoreboard(main);
            team.unregister();
            main.getObjective("kills").unregister();
            return null;
        });
        sent = List.copyOf(FakeRust.SCOREBOARD_SENT).subList(start, FakeRust.SCOREBOARD_SENT.size());
        assertEquals(List.of(Abi.SB_OBJECTIVE_REMOVE), opsOf(sent.get(0).data()));
        assertEquals(List.of(Abi.SB_OBJECTIVE_ADD, Abi.SB_DISPLAY, Abi.SB_SCORE_SET, Abi.SB_SCORE_SET, Abi.SB_TEAM_ADD),
                opsOf(sent.get(1).data()), "the main board comes back whole");
        assertEquals(6, sent.size());
    }

    @Test
    @Order(6)
    @SuppressWarnings({"deprecation", "removal"})
    void worldInfoComesFromRust() throws Exception {
        org.bukkit.World world = Bukkit.getWorlds().getFirst();
        assertEquals(24_000, world.getFullTime());
        assertEquals(6_000, world.getTime());
        assertEquals(12345, world.getSeed());
        assertEquals(org.bukkit.Difficulty.NORMAL, world.getDifficulty());
        assertEquals(64, world.getSpawnLocation().getBlockY());
        world.setTime(13_000);
        assertEquals(13_000, FakeRust.WORLD[Abi.WORLD_DAY_TIME]);
        assertEquals(13_000, world.getTime());
        world.setStorm(true);
        world.setThundering(true);
        assertEquals(3, FakeRust.WORLD[Abi.WORLD_WEATHER]);
        assertTrue(world.hasStorm() && world.isThundering());
        world.setStorm(false);
        world.setThundering(false);
        assertTrue(world.isClearWeather());
        world.setWeatherDuration(600);
        assertEquals(600, world.getWeatherDuration());
        world.setDifficulty(org.bukkit.Difficulty.HARD);
        assertEquals(3, FakeRust.WORLD[Abi.WORLD_DIFFICULTY]);
        world.setSpawnLocation(new org.bukkit.Location(world, 10.5, 70, -5.5));
        assertEquals(List.of(10L, 70L, -6L), List.of(FakeRust.WORLD[5], FakeRust.WORLD[6], FakeRust.WORLD[7]));

        assertEquals(25, world.getLoadedChunks().length);
        assertEquals(25, world.getChunkCount());
        assertTrue(world.isChunkLoaded(2, -2));
        assertFalse(world.isChunkLoaded(3, 0));

        world.setTime(6_000);
        world.setDifficulty(org.bukkit.Difficulty.NORMAL);
        world.setSpawnLocation(new org.bukkit.Location(world, 0, 64, 0));
        world.setWeatherDuration(0);
    }

    @Test
    @Order(6)
    @SuppressWarnings({"deprecation", "removal"})
    void registryFactsTagsAndIdsComeFromRust() throws Exception {
        assertTrue(org.bukkit.Tag.MINEABLE_PICKAXE.isTagged(Material.STONE));
        assertTrue(org.bukkit.Tag.DIRT.isTagged(Material.GRASS_BLOCK));
        assertFalse(org.bukkit.Tag.DIRT.isTagged(Material.STONE));
        assertTrue(org.bukkit.Tag.ITEMS_SWORDS.isTagged(Material.DIAMOND_SWORD));
        assertTrue(org.bukkit.Tag.LOGS.getValues().isEmpty(), "tags Rust does not send stay empty");
        assertEquals(2, ((java.util.Collection<?>) Bukkit.getTags(org.bukkit.Tag.REGISTRY_BLOCKS, Material.class)).size());

        var dirt = io.papermc.paper.registry.tag.TagKey.create(io.papermc.paper.registry.RegistryKey.BLOCK,
                net.kyori.adventure.key.Key.key("minecraft:dirt"));
        assertTrue(Registry.BLOCK.hasTag(dirt));
        assertTrue(Registry.BLOCK.getTag(dirt).contains(io.papermc.paper.registry.TypedKey.create(
                io.papermc.paper.registry.RegistryKey.BLOCK, net.kyori.adventure.key.Key.key("minecraft:grass_block"))));

        assertEquals(1561, Material.DIAMOND_SWORD.getMaxDurability());
        assertEquals(16, Material.ICE_BALL.getMaxStackSize(), "stack sizes come from the item data");
        assertEquals(16, org.bukkit.inventory.ItemType.ICE_BALL.getMaxStackSize());
        assertEquals(64, Material.TOTEM_OF_UNDYING.getMaxStackSize(),
                "an item the data lacks stacks like one without the component, no name rules");
        assertEquals(0, Material.ICE_BALL.getMaxDurability());
        assertTrue(Material.STONE.isSolid());
        assertTrue(Bukkit.getUnsafe().nextEntityId(Bukkit.getWorlds().getFirst()) >= 1_000_000,
                "fake entity ids come from the Rust counter");

        assertArrayEquals(new long[] {2_000_000, 3_000_000, 1_000_000}, Bukkit.getServer().getTickTimes());
        assertEquals(2.0, Bukkit.getServer().getAverageTickTime(), 1e-9);
        assertTrue(Bukkit.getServer().getTPS()[0] <= 20.0);
        Bukkit.shutdown();
        assertEquals("Server closed", plain(FakeRust.SHUTDOWNS.getLast()));
    }

    @Test
    @Order(6)
    void blockDataOfTheNewBlocksMapsTheirProperties() {
        org.bukkit.block.data.type.Jukebox jukebox =
                (org.bukkit.block.data.type.Jukebox) Material.JUKEBOX.createBlockData();
        assertFalse(jukebox.hasRecord());
        assertFalse(jukebox.isPlaylistMode());
        assertEquals("minecraft:jukebox[has_record=false,playlist_mode=false]", jukebox.getAsString());
        assertEquals("minecraft:jukebox", jukebox.getAsString(true), "nothing set yet");
        jukebox.setPlaylistMode(true);
        assertTrue(jukebox.isPlaylistMode());
        assertFalse(jukebox.hasRecord(), "the other property stays");
        assertEquals("minecraft:jukebox[playlist_mode=true]", jukebox.getAsString(true));
        assertEquals(8, dev.magnetite.bridge.world.StateBlockData.stateOf(jukebox));
        org.bukkit.block.data.type.Jukebox parsed =
                (org.bukkit.block.data.type.Jukebox) Bukkit.createBlockData("minecraft:jukebox[playlist_mode=true]");
        assertTrue(parsed.isPlaylistMode());
        assertEquals(jukebox, parsed);
        jukebox.setPlaylistMode(false);
        assertEquals(9, dev.magnetite.bridge.world.StateBlockData.stateOf(jukebox));
        org.bukkit.block.data.type.Jukebox playing =
                (org.bukkit.block.data.type.Jukebox) dev.magnetite.bridge.world.StateBlockData.ofState(6);
        assertTrue(playing.hasRecord());
        assertTrue(playing.isPlaylistMode());

        org.bukkit.block.data.type.IceCrystal crystal =
                (org.bukkit.block.data.type.IceCrystal) Material.ICE_CRYSTAL.createBlockData();
        assertEquals(BlockFace.UP, crystal.getFacing());
        assertEquals(6, crystal.getFaces().size());
        crystal.setFacing(BlockFace.WEST);
        crystal.setWaterlogged(true);
        assertEquals("minecraft:ice_crystal[facing=west,waterlogged=true]", crystal.getAsString());
        assertEquals(10 + 3 * 2, dev.magnetite.bridge.world.StateBlockData.stateOf(crystal));

        org.bukkit.block.data.type.Icicle icicle = (org.bukkit.block.data.type.Icicle) Material.ICICLE.createBlockData();
        assertEquals(org.bukkit.block.data.type.Speleothem.Thickness.TIP, icicle.getThickness());
        assertEquals(BlockFace.DOWN, icicle.getVerticalDirection());
        assertEquals(java.util.Set.of(BlockFace.UP, BlockFace.DOWN), icicle.getVerticalDirections());
        assertFalse(icicle.isAttached());
        icicle.setThickness(org.bukkit.block.data.type.Speleothem.Thickness.BASE);
        icicle.setAttached(true);
        assertEquals("minecraft:icicle[attached=true,thickness=base,vertical_direction=down,waterlogged=false]",
                icicle.getAsString());
    }

    @Test
    @Order(8)
    @SuppressWarnings({"deprecation", "removal"})
    void blocksComeFromRust() throws Exception {
        org.bukkit.World world = Bukkit.getWorlds().getFirst();
        List<Material> types = onServer(() -> List.of(world.getBlockAt(0, 62, 0).getType(),
                world.getBlockAt(0, 63, 0).getType(), world.getBlockAt(0, 64, 0).getType(),
                world.getChunkAt(0, 0).getBlock(1, 62, 1).getType()));
        assertEquals(List.of(Material.STONE, Material.GRASS_BLOCK, Material.AIR, Material.STONE), types);
        assertEquals(Material.STONE, onServer(() -> world.getBlockAt(0, 62, 0).getBlockData().getMaterial()));
        assertTrue(onServer(() -> world.getBlockAt(0, 64, 0).isEmpty()));

        onServer(() -> {
            world.getBlockAt(5, 70, 5).setType(Material.DIRT);
            return null;
        });
        assertEquals(FakeRust.DIRT, FakeRust.BLOCKS.get(blockKey(5, 70, 5)), "setType writes the default state");
        assertEquals(Material.DIRT, onServer(() -> world.getBlockAt(5, 70, 5).getType()));
        assertThrows(IllegalArgumentException.class, () -> world.getBlockAt(5, 70, 5).setType(Material.DIAMOND_SWORD));

        assertEquals(1, text(upCommand, STEVE, "mt block"));
        assertEquals("block GRASS_BLOCK then GOLD_BLOCK at 0 67 0 on Server thread", lastMessage(STEVE));

        // Off the Server thread a read hops there, at the next tick.
        long offThread = FakeRust.BLOCK_READS_OFF_THREAD.get();
        CompletableFuture<Material> hop = CompletableFuture.supplyAsync(() -> world.getBlockAt(0, 62, 0).getType());
        long deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(5);
        while (!hop.isDone() && System.nanoTime() < deadline) {
            runTicks(1);
            Thread.sleep(5);
        }
        assertEquals(Material.STONE, hop.get(1, TimeUnit.SECONDS));
        // Without a tick it waits one second, then falls back to air.
        assertEquals(Material.AIR, world.getBlockAt(0, 62, 0).getType());
        assertEquals(offThread + 2, FakeRust.BLOCK_READS_OFF_THREAD.get());
        runTicks(1);
    }

    @Test
    @Order(6)
    void spawnersAskTheSpawnerEventBeforeTheCreatureEvent() throws Exception {
        Plugin plugin = Bukkit.getPluginManager().getPlugin("MagnetiteTest");
        assertNotNull(plugin);
        List<String> seen = new java.util.concurrent.CopyOnWriteArrayList<>();
        AtomicBoolean cancelSpawner = new AtomicBoolean(true);
        org.bukkit.event.Listener listener = new org.bukkit.event.Listener() { };
        onServer(() -> {
            Bukkit.getPluginManager().registerEvent(org.bukkit.event.entity.SpawnerSpawnEvent.class, listener,
                    org.bukkit.event.EventPriority.NORMAL, (l, event) -> {
                        if (event instanceof org.bukkit.event.entity.SpawnerSpawnEvent spawn) {
                            seen.add("spawner " + spawn.getEntityType() + " " + (spawn.getSpawner() == null));
                            spawn.setCancelled(cancelSpawner.get());
                        }
                    }, plugin);
            Bukkit.getPluginManager().registerEvent(org.bukkit.event.entity.CreatureSpawnEvent.class, listener,
                    org.bukkit.event.EventPriority.NORMAL, (l, event) -> {
                        if (event instanceof org.bukkit.event.entity.CreatureSpawnEvent spawn) {
                            seen.add("creature " + spawn.getSpawnReason());
                            spawn.setCancelled(true);
                        }
                    }, plugin);
            return null;
        });
        // The harness table predates the event slot, so the upcall body is called directly.
        Wire.Writer base = new Wire.Writer().text("minecraft:pig").i32(4).i32(0)
                .i64(Double.doubleToLongBits(0.5)).i64(Double.doubleToLongBits(64)).i64(Double.doubleToLongBits(0.5));
        byte[] spawner = new Wire.Writer().raw(base.toBytes()).i32(0).i32(63).i32(0).toBytes();
        try (Arena arena = Arena.ofShared()) {
            MemorySegment out = arena.allocate(64);
            MemorySegment in = arena.allocateFrom(JAVA_BYTE, spawner);
            int n = onServer(() -> Upcalls.event(38, in, spawner.length, out, 64));
            assertEquals(1, n);
            assertEquals(2, out.get(JAVA_BYTE, 0), "a cancelled spawner event sets its own bit");
            assertEquals(List.of("spawner PIG true"), seen, "grass is no spawner, so the state is null");

            seen.clear();
            cancelSpawner.set(false);
            n = onServer(() -> Upcalls.event(38, in, spawner.length, out, 64));
            assertEquals(1, n);
            assertEquals(1, out.get(JAVA_BYTE, 0), "the creature event cancels like a failed add");
            assertEquals(List.of("spawner PIG true", "creature SPAWNER"), seen);

            // Other spawns carry no spawner block and skip the spawner event.
            seen.clear();
            byte[] plain = base.toBytes();
            MemorySegment bare = arena.allocateFrom(JAVA_BYTE, plain);
            onServer(() -> Upcalls.event(38, bare, plain.length, out, 64));
            assertEquals(List.of("creature SPAWNER"), seen);
        } finally {
            onServer(() -> {
                org.bukkit.event.HandlerList.unregisterAll(listener);
                return null;
            });
        }
    }

    @Test
    @Order(1)
    @SuppressWarnings("removal")
    void adaptersLoadWithThePluginSet() {
        Plugin base = Bukkit.getPluginManager().getPlugin("AdapterBase");
        Plugin adapter = Bukkit.getPluginManager().getPlugin("ExtAdapter");
        assertNotNull(base);
        assertNotNull(adapter);
        assertTrue(base.isEnabled() && adapter.isEnabled());
        assertTrue(logged("[ExtAdapter] base greets adapter"), "the adapter calls into the classes of its dependency");
        assertTrue(logged("[ExtAdapter] Loading adapter ExtAdapter v2"));
        assertTrue(logged("[AdapterBase] Loading AdapterBase v1"));
        assertTrue(logged("Loaded adapter ExtAdapter v2 from"));
        assertTrue(logged("readme.txt, only adapter jars load from the adapters folder"), "other files are reported");
        assertTrue(logged("Magnetite bridge ready with 2 plugins and 1 adapters"));
        // The adapter keeps its data with the plugins, while its jar stays in the adapters folder.
        Path plugins = Path.of("build", "harness", "plugins").toAbsolutePath();
        assertEquals(plugins.resolve("ExtAdapter"), adapter.getDataFolder().toPath().toAbsolutePath());
        assertEquals(plugins.resolve("AdapterBase"), base.getDataFolder().toPath().toAbsolutePath());
        dev.magnetite.bridge.plugin.MagnetitePluginManager manager = (dev.magnetite.bridge.plugin.MagnetitePluginManager)
                ((org.bukkit.plugin.SimplePluginManager) Bukkit.getPluginManager()).paperPluginManager;
        assertTrue(manager.isAdapter(adapter));
        assertFalse(manager.isAdapter(base));
    }

    @Test
    @Order(9)
    void preSpawnerEventCancelsOrAbortsBeforeTheEntityLoads() throws Exception {
        Plugin plugin = Bukkit.getPluginManager().getPlugin("MagnetiteTest");
        assertNotNull(plugin);
        List<String> seen = new java.util.concurrent.CopyOnWriteArrayList<>();
        AtomicReference<String> mode = new AtomicReference<>("pass");
        org.bukkit.event.Listener listener = new org.bukkit.event.Listener() { };
        onServer(() -> {
            Bukkit.getPluginManager().registerEvent(com.destroystokyo.paper.event.entity.PreCreatureSpawnEvent.class,
                    listener, org.bukkit.event.EventPriority.NORMAL, (l, event) -> {
                        if (event instanceof com.destroystokyo.paper.event.entity.PreSpawnerSpawnEvent pre) {
                            org.bukkit.Location spawner = pre.getSpawnerLocation();
                            seen.add(pre.getType() + " " + pre.getReason() + " " + pre.getSpawnLocation().getY() + " "
                                    + spawner.getBlockX() + "," + spawner.getBlockY() + "," + spawner.getBlockZ());
                            pre.setCancelled(!mode.get().equals("pass"));
                            pre.setShouldAbortSpawn(mode.get().equals("abort"));
                        }
                    }, plugin);
            return null;
        });
        // Type, world, spawn position and the spawner block, then the verdict flags.
        byte[] payload = new Wire.Writer().text("minecraft:zombie").i32(0)
                .i64(Double.doubleToLongBits(1.5)).i64(Double.doubleToLongBits(65)).i64(Double.doubleToLongBits(2.5))
                .i32(1).i32(64).i32(2).toBytes();
        try (Arena arena = Arena.ofShared()) {
            MemorySegment out = arena.allocate(64);
            MemorySegment in = arena.allocateFrom(JAVA_BYTE, payload);
            assertEquals(0, onServer(() -> Upcalls.event(64, in, payload.length, out, 64)), "a passed event says nothing");
            assertEquals(List.of("ZOMBIE SPAWNER 65.0 1,64,2"), seen);
            mode.set("cancel");
            assertEquals(1, onServer(() -> Upcalls.event(64, in, payload.length, out, 64)));
            assertEquals(1, out.get(JAVA_BYTE, 0), "a cancel resets the delay like a spawn");
            mode.set("abort");
            assertEquals(1, onServer(() -> Upcalls.event(64, in, payload.length, out, 64)));
            assertEquals(3, out.get(JAVA_BYTE, 0), "an abort also skips the other attempts");
        } finally {
            onServer(() -> {
                org.bukkit.event.HandlerList.unregisterAll(listener);
                return null;
            });
        }
    }

    @Test
    @Order(9)
    void worldHookEventsReadThePayloadsRustBuilds() throws Exception {
        HookEventHarness.run(BridgeHarnessTest::onServer);
    }

    @Test
    @Order(9)
    void menuTypeBuildersMakeTypedViewsBackedByTheOpenMenu() throws Exception {
        MenuViewHarness.run(BridgeHarnessTest::onServer);
    }

    @Test
    @Order(9)
    void lootTablesRollPlaceAndAskPluginsLikePaper() throws Exception {
        LootHarness.run(BridgeHarnessTest::onServer);
    }

    @Test
    @Order(9)
    void containerReadsRollLootLikePaper() throws Exception {
        ContainerHarness.run(BridgeHarnessTest::onServer);
    }

    @Test
    @Order(9)
    @SuppressWarnings({"deprecation", "removal"})
    void playerActionEventsReadTheirPayloadsAndAnswer() throws Exception {
        Plugin plugin = Bukkit.getPluginManager().getPlugin("MagnetiteTest");
        assertNotNull(plugin);
        List<String> seen = new java.util.concurrent.CopyOnWriteArrayList<>();
        org.bukkit.event.Listener listener = new org.bukkit.event.Listener() { };
        org.bukkit.event.EventPriority normal = org.bukkit.event.EventPriority.NORMAL;
        onServer(() -> {
            org.bukkit.plugin.PluginManager pm = Bukkit.getPluginManager();
            pm.registerEvent(org.bukkit.event.player.PlayerToggleFlightEvent.class, listener, normal, (l, e) -> {
                if (e instanceof org.bukkit.event.player.PlayerToggleFlightEvent f) {
                    seen.add("flight " + f.getPlayer().getName() + " " + f.isFlying());
                    f.setCancelled(true);
                }
            }, plugin);
            pm.registerEvent(org.bukkit.event.player.PlayerItemDamageEvent.class, listener, normal, (l, e) -> {
                if (e instanceof org.bukkit.event.player.PlayerItemDamageEvent d) {
                    seen.add("damage " + d.getItem().getType() + " " + d.getDamage() + " " + d.getOriginalDamage());
                    d.setDamage(5);
                }
            }, plugin);
            pm.registerEvent(org.bukkit.event.player.PlayerStatisticIncrementEvent.class, listener, normal, (l, e) -> {
                if (e instanceof org.bukkit.event.player.PlayerStatisticIncrementEvent s) {
                    seen.add("stat " + s.getStatistic() + " " + s.getMaterial() + " " + s.getPreviousValue() + " "
                            + s.getNewValue());
                    s.setCancelled(s.getStatistic() == org.bukkit.Statistic.JUMP);
                }
            }, plugin);
            pm.registerEvent(org.bukkit.event.player.PlayerVelocityEvent.class, listener, normal, (l, e) -> {
                if (e instanceof org.bukkit.event.player.PlayerVelocityEvent v) {
                    seen.add("velocity " + v.getVelocity().getY());
                    v.setVelocity(new org.bukkit.util.Vector(0, 1, 0));
                }
            }, plugin);
            pm.registerEvent(org.bukkit.event.player.PlayerRecipeDiscoverEvent.class, listener, normal, (l, e) -> {
                if (e instanceof org.bukkit.event.player.PlayerRecipeDiscoverEvent r) {
                    seen.add("recipe " + r.getRecipe());
                    r.shouldShowNotification(false);
                }
            }, plugin);
            pm.registerEvent(org.bukkit.event.player.PlayerBucketFillEvent.class, listener, normal, (l, e) -> {
                if (e instanceof org.bukkit.event.player.PlayerBucketFillEvent b) {
                    seen.add("fill " + b.getBlock().getX() + "," + b.getBlock().getY() + " " + b.getBlockFace() + " "
                            + b.getBucket() + " " + b.getItemStack().getType() + " " + b.getHand());
                    b.setItemStack(new ItemStack(Material.GOLD_BLOCK));
                }
            }, plugin);
            pm.registerEvent(org.bukkit.event.player.PlayerEditBookEvent.class, listener, normal, (l, e) -> {
                if (e instanceof org.bukkit.event.player.PlayerEditBookEvent b) {
                    seen.add("book " + b.getSlot() + " " + b.isSigning() + " " + b.getPreviousBookMeta().getPages()
                            + " " + b.getNewBookMeta().getPages());
                    b.setSigning(false);
                }
            }, plugin);
            return null;
        });
        try (Arena arena = Arena.ofShared()) {
            byte[] r = fire(arena, 73, new Wire.Writer().i32(STEVE).i32(1).toBytes());
            assertArrayEquals(new byte[] {1}, r, "a cancelled flight toggle");

            // Item wear, fired through the hooks, starts with the world.
            byte[] sword = dev.magnetite.bridge.inventory.ItemCodec.encode(new ItemStack(Material.DIAMOND_SWORD));
            r = fire(arena, 75, new Wire.Writer().i32(0).i32(STEVE).bytes(sword).i32(1).i32(2).toBytes());
            assertEquals(0, r[0]);
            assertEquals(5, rest(r).i32(), "the listener damage");

            r = fire(arena, 79, new Wire.Writer().i32(STEVE).i32(8).text("minecraft:jump").i32(3).i32(4).toBytes());
            assertArrayEquals(new byte[] {1}, r, "a cancelled jump stat");
            r = fire(arena, 79, new Wire.Writer().i32(STEVE).i32(0).text("minecraft:stone").i32(0).i32(1).toBytes());
            assertEquals(0, r.length, "a mined block stat passes");

            Wire.Writer v = new Wire.Writer().i32(STEVE);
            for (double c : new double[] {0.1, 0.2, 0.3}) {
                v.i64(Double.doubleToLongBits(c));
            }
            r = fire(arena, 81, v.toBytes());
            assertEquals(2, r[0], "a changed velocity");
            Wire.Reader vel = rest(r);
            assertEquals(0.0, Double.longBitsToDouble(vel.i64()));
            assertEquals(1.0, Double.longBitsToDouble(vel.i64()));

            r = fire(arena, 82, new Wire.Writer().i32(STEVE).text("minecraft:stick").i32(1).toBytes());
            assertArrayEquals(new byte[] {2}, r, "a hidden recipe toast");

            byte[] bucket = dev.magnetite.bridge.inventory.ItemCodec.encode(new ItemStack(Material.STONE));
            byte[] water = dev.magnetite.bridge.inventory.ItemCodec.encode(new ItemStack(Material.ENDER_PEARL));
            r = fire(arena, 67, new Wire.Writer().i32(0).i32(STEVE).i32(1).i32(64).i32(2).i32(1).i32(64).i32(2)
                    .i32(1).i32(0).bytes(bucket).bytes(water).toBytes());
            assertEquals(0, r[0]);
            ItemStack filled = dev.magnetite.bridge.inventory.ItemCodec.decode(rest(r).bytes());
            assertNotNull(filled, java.util.Arrays.toString(r) + " " + seen);
            assertEquals(Material.GOLD_BLOCK, filled.getType(), "the listener item");

            Wire.Writer book = new Wire.Writer().i32(STEVE).i32(3).i32(1).i32(1).text("old").i32(1).text("new")
                    .text("Title").text("Steve");
            r = fire(arena, 80, book.toBytes());
            assertEquals(0, r[0], "a book the listener left unsigned");
            Wire.Reader pages = rest(r);
            pages.text();
            pages.text();
            assertEquals(1, pages.i32());
            assertEquals("new", pages.text());

            assertEquals(List.of("flight Steve true", "damage DIAMOND_SWORD 1 2", "stat JUMP null 3 4",
                    "stat MINE_BLOCK STONE 0 1", "velocity 0.2", "recipe minecraft:stick",
                    "fill 1,64 UP STONE ENDER_PEARL HAND", "book 3 true [old] [new]"), seen);
        } finally {
            onServer(() -> {
                org.bukkit.event.HandlerList.unregisterAll(listener);
                return null;
            });
        }
    }

    // Runs one game event upcall on the server thread and returns its result bytes.
    private static byte[] fire(Arena arena, int kind, byte[] payload) throws Exception {
        MemorySegment out = arena.allocate(4096);
        MemorySegment in = arena.allocateFrom(JAVA_BYTE, payload);
        int n = onServer(() -> Upcalls.event(kind, in, payload.length, out, 4096));
        return out.asSlice(0, n).toArray(JAVA_BYTE);
    }

    // A reader over the result fields after the flag byte.
    private static Wire.Reader rest(byte[] result) {
        return new Wire.Reader(java.util.Arrays.copyOfRange(result, 1, result.length));
    }

    @Test
    @Order(14)
    @SuppressWarnings("removal")
    void worldApiOnATableWithoutTheHostCallKeepsVanillaAnswers() throws Exception {
        org.bukkit.World world = Bukkit.getWorlds().getFirst();
        onServer(() -> {
            // Spawn settings fall back to the vanilla caps and spawn ticks.
            assertEquals(70, world.getSpawnLimit(org.bukkit.entity.SpawnCategory.MONSTER));
            assertEquals(400, world.getTicksPerSpawns(org.bukkit.entity.SpawnCategory.ANIMAL));
            assertEquals(1, world.getTicksPerSpawns(org.bukkit.entity.SpawnCategory.MONSTER));
            assertThrows(IllegalArgumentException.class,
                    () -> world.getSpawnLimit(org.bukkit.entity.SpawnCategory.MISC));
            assertTrue(world.getAllowMonsters() && world.getAllowAnimals());
            // The weather timers live in Rust, without it they read zero and writes go nowhere.
            world.setThunderDuration(500);
            world.setClearWeatherDuration(700);
            assertEquals(0, world.getThunderDuration());
            assertEquals(0, world.getClearWeatherDuration());
            // Chunks need Rust for tickets and forcing, so nothing is held.
            assertFalse(world.isChunkForceLoaded(0, 0));
            assertTrue(world.getForceLoadedChunks().isEmpty());
            assertTrue(world.getPluginChunkTickets().isEmpty());
            assertThrows(IllegalArgumentException.class, () -> world.addPluginChunkTicket(0, 0, null));
            assertTrue(world.getPluginChunkTickets(0, 0).isEmpty());
            assertTrue(world.isChunkGenerated(40, 40));
            assertTrue(world.unloadChunkRequest(0, 0));
            // The area of a box covers every chunk it touches.
            assertEquals(4, world.getIntersectingChunks(new org.bukkit.util.BoundingBox(-1, 0, -1, 1, 5, 1)).size());
            org.bukkit.block.Block block = world.getBlockAt(17, 64, -3);
            assertEquals(world.getChunkAt(1, -1), world.getChunkAt(block));
            assertTrue(world.getFeatureFlags().contains(org.bukkit.FeatureFlag.VANILLA));
            // Without the block facts the plain answers stay.
            assertFalse(org.bukkit.block.BlockType.STONE.isFlammable());
            assertEquals(0.6f, org.bukkit.block.BlockType.STONE.getSlipperiness());
            // Arguments are checked before Rust is asked.
            assertThrows(IllegalArgumentException.class, () -> world.strikeLightning(null));
            assertThrows(IllegalArgumentException.class, () -> block.applyBoneMeal(org.bukkit.block.BlockFace.NORTH_EAST));
            assertThrows(IllegalStateException.class,
                    () -> world.strikeLightning(new org.bukkit.Location(world, 0, 64, 0)));
            return null;
        });
    }

    // Helpers

    /** A dummy plugin and a dependent adapter, compiled here so neither is on the class path. */
    private static void writeAdapterJars(Path root, Path plugins, Path adapters) throws IOException {
        Path src = root.resolve("adapter-src");
        Path baseClasses = compilePlugin(src.resolve("base"), "dummy.base.BasePlugin", """
                package dummy.base;

                public final class BasePlugin extends org.bukkit.plugin.java.JavaPlugin {
                    public static String greet(String who) {
                        return "base greets " + who;
                    }
                }
                """, null);
        Path adapterClasses = compilePlugin(src.resolve("ext"), "dummy.ext.ExtAdapter", """
                package dummy.ext;

                public final class ExtAdapter extends org.bukkit.plugin.java.JavaPlugin {
                    @Override
                    public void onEnable() {
                        getLogger().info(dummy.base.BasePlugin.greet("adapter"));
                    }
                }
                """, baseClasses);
        jarPlugin(baseClasses, plugins.resolve("adapter-base.jar"),
                "name: AdapterBase\nversion: 1\nmain: dummy.base.BasePlugin\napi-version: '1.21'\n");
        Files.createDirectories(adapters);
        jarPlugin(adapterClasses, adapters.resolve("ext-adapter.jar"),
                "name: ExtAdapter\nversion: 2\nmain: dummy.ext.ExtAdapter\napi-version: '1.21'\ndepend: [AdapterBase]\n");
        Files.writeString(adapters.resolve("readme.txt"), "not a jar");
    }

    private static Path compilePlugin(Path dir, String className, String source, Path extra) throws IOException {
        Path file = dir.resolve("src").resolve(className.replace('.', '/') + ".java");
        Files.createDirectories(file.getParent());
        Files.writeString(file, source);
        Path out = Files.createDirectories(dir.resolve("classes"));
        String classpath = System.getProperty("magnetite.test.classpath")
                + (extra == null ? "" : java.io.File.pathSeparator + extra);
        int code = javax.tools.ToolProvider.getSystemJavaCompiler().run(null, null, null, "-proc:none",
                "-classpath", classpath, "-d", out.toString(), file.toString());
        assertEquals(0, code, "compiling " + className);
        return out;
    }

    private static void jarPlugin(Path classes, Path to, String pluginYml) throws IOException {
        try (java.util.jar.JarOutputStream out = new java.util.jar.JarOutputStream(Files.newOutputStream(to));
                Stream<Path> files = Files.walk(classes)) {
            out.putNextEntry(new java.util.jar.JarEntry("plugin.yml"));
            out.write(pluginYml.getBytes(StandardCharsets.UTF_8));
            out.closeEntry();
            for (Path p : (Iterable<Path>) files.filter(Files::isRegularFile)::iterator) {
                out.putNextEntry(new java.util.jar.JarEntry(classes.relativize(p).toString().replace(java.io.File.separatorChar, '/')));
                out.write(Files.readAllBytes(p));
                out.closeEntry();
            }
        }
    }

    private static List<FakeRust.Ui> ui(int start, int id) {
        List<FakeRust.Ui> all = List.copyOf(FakeRust.UI);
        return all.subList(start, all.size()).stream().filter(u -> u.id() == id).toList();
    }

    // Op codes of one scoreboard batch, read with the field layout of each op.
    private static List<Integer> opsOf(byte[] data) {
        Wire.Reader r = new Wire.Reader(data);
        List<Integer> ops = new java.util.ArrayList<>();
        while (r.hasMore()) {
            int op = r.i32();
            ops.add(op);
            switch (op) {
                case Abi.SB_OBJECTIVE_ADD, Abi.SB_OBJECTIVE_UPDATE, Abi.SB_SCORE_SET -> {
                    r.text();
                    r.text();
                    r.i32();
                }
                case Abi.SB_OBJECTIVE_REMOVE, Abi.SB_TEAM_REMOVE -> r.text();
                case Abi.SB_DISPLAY -> {
                    r.i32();
                    r.text();
                }
                case Abi.SB_SCORE_RESET -> {
                    r.text();
                    r.text();
                }
                case Abi.SB_TEAM_ADD, Abi.SB_TEAM_UPDATE -> {
                    r.text();
                    for (int i = 0; i < 3; i++) {
                        r.text();
                    }
                    for (int i = 0; i < 4; i++) {
                        r.i32();
                    }
                    if (op == Abi.SB_TEAM_ADD) {
                        texts(r);
                    }
                }
                case Abi.SB_TEAM_JOIN, Abi.SB_TEAM_LEAVE -> {
                    r.text();
                    texts(r);
                }
                default -> throw new IllegalStateException("Unknown op " + op);
            }
        }
        return ops;
    }

    private static void texts(Wire.Reader r) {
        int count = r.i32();
        for (int i = 0; i < count; i++) {
            r.text();
        }
    }

    // Same packing as the fake block map.
    private static long blockKey(int x, int y, int z) {
        return ((long) x & 0x3FFFFFF) << 38 | ((long) z & 0x3FFFFFF) << 12 | (y & 0xFFF);
    }

    @SuppressWarnings("deprecation")
    private static org.apache.logging.log4j.Logger log4j(Plugin plugin) {
        return plugin.getLog4JLogger();
    }

    private static String camel(String name) {
        String[] parts = name.toLowerCase(Locale.ROOT).split("_");
        StringBuilder out = new StringBuilder(parts[0]);
        for (int i = 1; i < parts.length; i++) {
            out.append(Character.toUpperCase(parts[i].charAt(0))).append(parts[i].substring(1));
        }
        return out.toString();
    }

    private static MethodHandle upcall(Slot slot) {
        long address = table.get(JAVA_LONG, slot.offset());
        assertNotEquals(0L, address, slot + " was not written");
        return Linker.nativeLinker().downcallHandle(MemorySegment.ofAddress(address), slot.descriptor());
    }

    private static <T> T onServer(Callable<T> task) throws Exception {
        return SERVER.submit(task).get(30, TimeUnit.SECONDS);
    }

    private static Object invoke(MethodHandle handle, Object... args) {
        try {
            return handle.invokeWithArguments(args);
        } catch (Throwable t) {
            throw new IllegalStateException(t);
        }
    }

    private static void call(MethodHandle handle, int id) throws Exception {
        onServer(() -> invoke(handle, id));
    }

    private static int text(MethodHandle handle, int id, String text) throws Exception {
        return onServer(() -> {
            try (Arena arena = Arena.ofConfined()) {
                byte[] bytes = text.getBytes(StandardCharsets.UTF_8);
                MemorySegment segment = arena.allocateFrom(JAVA_BYTE, bytes);
                return (Integer) invoke(handle, id, segment, bytes.length);
            }
        });
    }

    private static int consoleLine(String line) throws Exception {
        return onServer(() -> {
            try (Arena arena = Arena.ofConfined()) {
                byte[] bytes = line.getBytes(StandardCharsets.UTF_8);
                return (Integer) invoke(upcall(Slot.UP_CONSOLE_COMMAND), arena.allocateFrom(JAVA_BYTE, bytes),
                        bytes.length);
            }
        });
    }

    // Calls pre login on the current thread and returns the reason when denied.
    private static int preLogin(UUID uuid, String name) {
        try (Arena arena = Arena.ofConfined()) {
            byte[] bytes = name.getBytes(StandardCharsets.UTF_8);
            MemorySegment id = arena.allocateFrom(JAVA_LONG, uuid.getMostSignificantBits(),
                    uuid.getLeastSignificantBits());
            MemorySegment address = arena.allocateFrom(JAVA_BYTE, (byte) 10, (byte) 0, (byte) 0, (byte) 7);
            MemorySegment out = arena.allocate(256);
            return (Integer) invoke(upcall(Slot.UP_PLAYER_PRE_LOGIN), id, arena.allocateFrom(JAVA_BYTE, bytes),
                    bytes.length, address, 4, out, 256);
        }
    }

    private static String preLoginReason(UUID uuid, String name) {
        try (Arena arena = Arena.ofConfined()) {
            byte[] bytes = name.getBytes(StandardCharsets.UTF_8);
            MemorySegment id = arena.allocateFrom(JAVA_LONG, uuid.getMostSignificantBits(),
                    uuid.getLeastSignificantBits());
            MemorySegment address = arena.allocateFrom(JAVA_BYTE, (byte) 10, (byte) 0, (byte) 0, (byte) 7);
            MemorySegment out = arena.allocate(256);
            int code = (Integer) invoke(upcall(Slot.UP_PLAYER_PRE_LOGIN), id, arena.allocateFrom(JAVA_BYTE, bytes),
                    bytes.length, address, 4, out, 256);
            assertTrue(code > 1, "denied");
            return new String(out.asSlice(0, code - 1).toArray(JAVA_BYTE), StandardCharsets.UTF_8);
        }
    }

    private static int login(int id) throws Exception {
        return onServer(() -> {
            try (Arena arena = Arena.ofConfined()) {
                return (Integer) invoke(upcall(Slot.UP_PLAYER_LOGIN), id, arena.allocate(256), 256);
            }
        });
    }

    private static void payload(int id, String channel, byte[] data) throws Exception {
        onServer(() -> {
            try (Arena arena = Arena.ofConfined()) {
                byte[] name = channel.getBytes(StandardCharsets.UTF_8);
                invoke(upcall(Slot.UP_PLUGIN_MESSAGE), id, arena.allocateFrom(JAVA_BYTE, name), name.length,
                        arena.allocateFrom(JAVA_BYTE, data), data.length);
                return null;
            }
        });
    }

    private static void runTicks(int count) throws Exception {
        for (int i = 0; i < count; i++) {
            long tick = FakeRust.TICK.incrementAndGet();
            onServer(() -> invoke(upRunTasks, tick));
        }
    }

    private static boolean logged(String fragment) {
        return FakeRust.LOGS.stream().anyMatch(line -> line.contains(fragment));
    }

    @Test
    @Order(6)
    @SuppressWarnings({"deprecation", "removal"})
    void playerApiDefaultsMenusMerchantsAndConversations() throws Exception {
        Player steve = Bukkit.getPlayerExact("Steve");
        Player alex = Bukkit.getPlayerExact("Alex");
        Plugin plugin = Bukkit.getPluginManager().getPlugin("MagnetiteTest");
        assertNotNull(steve);
        assertNotNull(alex);
        assertNotNull(plugin);
        // Without the host call a player shows the vanilla defaults.
        assertEquals(300, steve.getRemainingAir());
        assertEquals(300, steve.getMaximumAir());
        assertEquals(20, steve.getMaximumNoDamageTicks());
        assertEquals(20, steve.getMaxFireTicks());
        assertEquals(140, steve.getMaxFreezeTicks());
        assertEquals(10, steve.getSaturatedRegenRate());
        assertEquals(80, steve.getStarvationRate());
        assertFalse(steve.isDead());
        assertTrue(steve.getCanPickupItems());
        assertEquals(org.bukkit.SoundCategory.PLAYERS, steve.getSoundCategory());
        assertEquals(org.bukkit.Sound.ENTITY_PLAYER_BIG_FALL, steve.getFallDamageSound(5));
        assertEquals(org.bukkit.Sound.ENTITY_PLAYER_SMALL_FALL, steve.getFallDamageSound(4));
        assertThrows(UnsupportedOperationException.class, steve::remove);
        assertNull(steve.createSnapshot());
        // Statistics map to the vanilla custom stat ids.
        assertEquals("minecraft:play_time",
                dev.magnetite.bridge.entity.Statistics.customId(org.bukkit.Statistic.PLAY_ONE_MINUTE));
        assertEquals("minecraft:jump", dev.magnetite.bridge.entity.Statistics.customId(org.bukkit.Statistic.JUMP));
        assertEquals("minecraft:interact_with_crafting_table",
                dev.magnetite.bridge.entity.Statistics.customId(org.bukkit.Statistic.CRAFTING_TABLE_INTERACTION));
        // Plugin inventories of the workstation types open as their menus.
        assertEquals(113, dev.magnetite.bridge.inventory.PluginMenu.code(
                org.bukkit.event.inventory.InventoryType.WORKBENCH, 10));
        assertEquals(110, dev.magnetite.bridge.inventory.PluginMenu.code(
                org.bukkit.event.inventory.InventoryType.FURNACE, 3));
        assertThrows(IllegalArgumentException.class, () -> dev.magnetite.bridge.inventory.PluginMenu.code(
                org.bukkit.event.inventory.InventoryType.PLAYER, 41));
        // The jukebox menu has its own code and shows as its menu type.
        assertEquals(125, dev.magnetite.bridge.inventory.PluginMenu.JUKEBOX_CODE);
        assertEquals(org.bukkit.inventory.MenuType.JUKEBOX, new dev.magnetite.bridge.inventory.MagnetiteInventoryView(
                steve, Bukkit.createInventory(null, 27), steve.getInventory(), net.kyori.adventure.text.Component.empty(),
                org.bukkit.inventory.MenuType.JUKEBOX).getMenuType());
        // Merchants a plugin makes keep their recipes.
        org.bukkit.inventory.Merchant shop = Bukkit.createMerchant("Shop");
        shop.setRecipes(List.of(new org.bukkit.inventory.MerchantRecipe(new ItemStack(Material.EMERALD), 3)));
        assertEquals(1, shop.getRecipeCount());
        assertEquals(Material.EMERALD, shop.getRecipe(0).getResult().getType());
        assertFalse(shop.isTrading());
        // Server icons are 64 pixel PNG data urls.
        org.bukkit.util.CachedServerIcon icon = Bukkit.loadServerIcon(
                new java.awt.image.BufferedImage(64, 64, java.awt.image.BufferedImage.TYPE_INT_ARGB));
        assertTrue(icon.getData().startsWith("data:image/png;base64,"));
        assertThrows(IllegalArgumentException.class, () -> Bukkit.loadServerIcon(
                new java.awt.image.BufferedImage(32, 32, java.awt.image.BufferedImage.TYPE_INT_ARGB)));
        // Plugin time and weather stay with the player.
        onServer(() -> {
            steve.setPlayerTime(1000, true);
            steve.setPlayerWeather(org.bukkit.WeatherType.DOWNFALL);
            return null;
        });
        assertEquals(steve.getWorld().getTime() + 1000, steve.getPlayerTime());
        assertEquals(1000, steve.getPlayerTimeOffset());
        assertEquals(org.bukkit.WeatherType.DOWNFALL, steve.getPlayerWeather());
        onServer(() -> {
            steve.setPlayerTime(500, false);
            return null;
        });
        assertEquals(500, steve.getPlayerTime());
        assertFalse(steve.isPlayerTimeRelative());
        onServer(() -> {
            steve.resetPlayerTime();
            steve.resetPlayerWeather();
            return null;
        });
        assertEquals(steve.getWorld().getTime(), steve.getPlayerTime());
        assertNull(steve.getPlayerWeather());
        // Tab list listing and allies.
        assertTrue(steve.isListed(alex));
        assertTrue(steve.unlistPlayer(alex));
        assertFalse(steve.isListed(alex));
        assertTrue(steve.listPlayer(alex));
        assertTrue(steve.isListed(alex));
        net.kyori.adventure.key.Key rule = net.kyori.adventure.key.Key.key("mt", "everyone");
        steve.addAdditionalAlliedRule(rule, e -> true);
        assertTrue(steve.isAlliedTo(alex));
        steve.removeAdditionalAlliedRule(rule);
        assertFalse(steve.isAlliedTo(alex));
        // A conversation takes the next chat line instead of the chat.
        AtomicReference<String> answer = new AtomicReference<>();
        onServer(() -> {
            org.bukkit.conversations.Conversation c = new org.bukkit.conversations.ConversationFactory(plugin)
                    .withLocalEcho(false)
                    .withFirstPrompt(new org.bukkit.conversations.StringPrompt() {
                        @Override
                        public String getPromptText(org.bukkit.conversations.ConversationContext context) {
                            return "your name?";
                        }

                        @Override
                        public org.bukkit.conversations.Prompt acceptInput(
                                org.bukkit.conversations.ConversationContext context, String input) {
                            answer.set(input);
                            return org.bukkit.conversations.Prompt.END_OF_CONVERSATION;
                        }
                    }).buildConversation(steve);
            c.begin();
            return null;
        });
        assertTrue(steve.isConversing());
        assertEquals("your name?", lastMessage(STEVE));
        int before = FakeRust.BROADCASTS.size();
        assertEquals(1, text(upChat, STEVE, "Bob"));
        assertEquals("Bob", answer.get());
        assertFalse(steve.isConversing());
        Thread.sleep(200);
        assertEquals(before, FakeRust.BROADCASTS.size(), "the line went to the conversation");
    }

    private static String plain(String json) {
        return PlainTextComponentSerializer.plainText().serialize(GsonComponentSerializer.gson().deserialize(json));
    }

    private static List<String> plainMessages(int id) {
        return FakeRust.messages(id).stream().map(BridgeHarnessTest::plain).toList();
    }

    private static String lastMessage(int id) {
        List<String> messages = FakeRust.messages(id);
        assertFalse(messages.isEmpty(), "no message for " + id);
        return plain(messages.getLast());
    }

    private static void deleteTree(Path root) throws IOException {
        if (!Files.exists(root)) {
            return;
        }
        try (Stream<Path> walk = Files.walk(root)) {
            for (Path p : walk.sorted(Comparator.reverseOrder()).toList()) {
                Files.deleteIfExists(p);
            }
        }
    }
}
