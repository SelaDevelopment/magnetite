package dev.magnetite.bridge.server;

import static java.lang.foreign.ValueLayout.JAVA_BYTE;
import static java.lang.foreign.ValueLayout.JAVA_DOUBLE;
import static java.lang.foreign.ValueLayout.JAVA_INT;

import com.destroystokyo.paper.event.brigadier.AsyncPlayerSendCommandsEvent;
import com.destroystokyo.paper.event.server.AsyncTabCompleteEvent;
import com.destroystokyo.paper.event.server.ServerTickEndEvent;
import com.destroystokyo.paper.event.server.ServerTickStartEvent;
import com.mojang.brigadier.Message;
import com.mojang.brigadier.suggestion.Suggestion;
import com.mojang.brigadier.suggestion.Suggestions;
import com.mojang.brigadier.tree.CommandNode;
import com.mojang.brigadier.tree.LiteralCommandNode;
import com.mojang.brigadier.tree.RootCommandNode;
import dev.magnetite.bridge.Abi;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.NativeTable;
import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.UpcallHandler;
import dev.magnetite.bridge.VanillaMode;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.api.BlockBatches;
import dev.magnetite.bridge.api.PluginCosts;
import dev.magnetite.bridge.api.Snapshots;
import dev.magnetite.bridge.api.TileTasks;
import dev.magnetite.bridge.command.ComponentMessages;
import dev.magnetite.bridge.command.MagnetiteCommands;
import dev.magnetite.bridge.command.VanillaCommand;
import dev.magnetite.bridge.command.VanillaCommands;
import dev.magnetite.bridge.command.VanillaRights;
import dev.magnetite.bridge.entity.EntityApis;
import dev.magnetite.bridge.entity.MagnetiteMob;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.entity.NameCache;
import dev.magnetite.bridge.entity.PluginMerchant;
import dev.magnetite.bridge.generator.GeneratorHost;
import dev.magnetite.bridge.inventory.MenuTop;
import dev.magnetite.bridge.inventory.PluginMenu;
import dev.magnetite.bridge.map.MapPusher;
import dev.magnetite.bridge.net.PacketLayer;
import dev.magnetite.bridge.net.PlayerChannels;
import dev.magnetite.bridge.vanilla.LiveTick;
import dev.magnetite.bridge.vanilla.OwnEntities;
import dev.magnetite.bridge.vanilla.PacketSender;
import dev.magnetite.bridge.vanilla.SharedMaps;
import dev.magnetite.bridge.world.ChunkLoads;
import io.papermc.paper.command.brigadier.CommandSourceStack;
import java.lang.foreign.MemorySegment;
import java.net.InetAddress;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.TreeSet;
import java.util.concurrent.Future;
import java.util.concurrent.TimeUnit;
import java.util.logging.Level;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.format.NamedTextColor;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.World;
import org.bukkit.command.Command;
import org.bukkit.command.CommandSender;
import org.bukkit.entity.Player;
import org.bukkit.event.inventory.InventoryCloseEvent;
import org.bukkit.event.player.PlayerCommandPreprocessEvent;
import org.bukkit.event.player.PlayerCommandSendEvent;
import org.bukkit.event.player.PlayerJoinEvent;
import org.bukkit.event.player.PlayerKickEvent;
import org.bukkit.event.player.PlayerLoginEvent;
import org.bukkit.event.player.PlayerMoveEvent;
import org.bukkit.event.player.PlayerQuitEvent;
import org.bukkit.event.server.RemoteServerCommandEvent;
import org.bukkit.event.server.ServerCommandEvent;
import org.bukkit.event.server.TabCompleteEvent;
import org.jspecify.annotations.Nullable;

/** Turns upcalls into Bukkit events and task runs on the Server thread. */
public final class Dispatcher implements UpcallHandler {

    private final MagnetiteServer server;

    private final GameEvents events;

    Dispatcher(MagnetiteServer server) {
        this.server = server;
        this.events = new GameEvents(server);
    }

    @Override
    public byte[] event(int kind, byte[] payload) {
        if (kind == HAS_PERMISSION) {
            return hasPermission(new Wire.Reader(payload));
        }
        if (kind == ACCOUNT) {
            return account(new Wire.Reader(payload));
        }
        // The ping arrives on a network thread and must not touch the Server thread event state.
        if (kind == GameEvent.SERVER_PING.id()) {
            try {
                return WorldHookEvents.handle(server, GameEvent.SERVER_PING, payload);
            } catch (RuntimeException e) {
                server.getLogger().log(Level.SEVERE, "Server list ping event failed", e);
                return new byte[0];
            }
        }
        return events.handle(kind, payload);
    }

    // One grants and two refuses. Zero means that Java does not know the player.
    private byte[] hasPermission(Wire.Reader in) {
        MagnetitePlayer player = server.players().get(in.i32());
        return new byte[]{(byte) (player == null ? 0 : player.hasPermission(in.text()) ? 1 : 2)};
    }

    // Name, digest and an optional address. Empty when Rust checks the account itself.
    private static byte[] account(Wire.Reader in) {
        PacketLayer layer = PlayerChannels.layer();
        if (layer == null) {
            return new byte[0];
        }
        String name = in.text();
        String digest = in.text();
        String address = in.text();
        return layer.account(name, digest, address.isEmpty() ? null : InetAddress.ofLiteral(address));
    }

    @Override
    public void runTasks(long tick) {
        if (tick == TileTasks.TICK) {
            TileTasks.run();
            return;
        }
        PlayerChannels.runWaiting();
        Snapshots.poll();
        if (tick < 0) {
            // Rust asks between ticks while packets or questions wait.
            ChunkLoads.tick();
            ServerThread.answer();
            return;
        }
        long start = System.nanoTime();
        server.scoreboards().tick();
        server.runInternalTasks();
        BlockBatches.poll();
        if (VanillaMode.ready()) {
            LiveTick.start(tick);
        }
        if (ServerTickStartEvent.getHandlerList().getRegisteredListeners().length > 0) {
            server.plugins().callEvent(new ServerTickStartEvent((int) tick));
        }
        ChunkLoads.tick();
        server.bukkitScheduler().heartbeat(tick);
        server.globalQueue().tick(tick);
        // Plugin mob goals run their code here from what the goal selectors did.
        MagnetiteMobGoals.tickAll();
        for (MagnetitePlayer player : server.players().online()) {
            player.entityScheduler().tick(tick);
            player.pollCookies();
            // Validators of built menu views run each tick.
            player.tickMenu();
        }
        PluginMenu.tick();
        EntityApis.tickSchedulers(tick);
        if (VanillaMode.ready()) {
            OwnEntities.tick();
        }
        MagnetiteMob.release();
        // Maps with plugin renderers draw for the players holding them.
        MapPusher.tick(tick, server.players().online());
        if (VanillaMode.ready()) {
            SharedMaps.tick(tick);
            PacketSender.tick();
        }
        // Trades in plugin merchant menus count on their recipes.
        PluginMerchant.tick();
        JavaMemoryReport.tick(tick);
        // Catches plugins that edit handler lists, populator lists or the command map directly.
        GeneratorHost.syncPopulators();
        server.plugins().tickEventFlags(tick);
        server.saveWorldValues();
        long end = System.nanoTime();
        if (ServerTickEndEvent.getHandlerList().getRegisteredListeners().length > 0) {
            long used = end - start;
            server.plugins().callEvent(new ServerTickEndEvent((int) tick, used / 1_000_000.0,
                    Math.max(0, 50_000_000L - used)));
        }
        server.tickStats().record(start, end);
        PluginCosts.roll();
    }

    @Override
    public void playerJoin(int id) {
        boolean fresh = server.players().get(id) == null;
        // A version 1 table has no login upcalls.
        if (fresh && !Native.abi2()) {
            String reason = login(id);
            if (reason != null) {
                Native.kick(id, reason);
                return;
            }
        }
        MagnetitePlayer player = server.players().getOrCreate(id);
        if (player == null) {
            return;
        }
        player.joined();
        // A player whose cached name differs joins as renamed.
        String former = NameCache.takeFormerName(player.getUniqueId());
        String text = former == null ? player.getName() + " joined the game"
                : player.getName() + " (formerly known as " + former + ") joined the game";
        Notice notice = Notice.of(id, Component.text(text, NamedTextColor.YELLOW));
        PlayerJoinEvent event = new PlayerJoinEvent(player, notice.message());
        server.plugins().callEvent(event);
        notice.finish(server, id, event.joinMessage());
    }

    @Override
    @SuppressWarnings("deprecation")
    public @Nullable String login(int id) {
        MagnetitePlayer player = server.players().awaited(id);
        if (player == null) {
            throw new IllegalStateException("no player " + id);
        }
        InetAddress address = player.getAddress().getAddress();
        String host = Native.clientInfo(id, Abi.INFO_VIRTUAL_HOST);
        PlayerLoginEvent login = new PlayerLoginEvent(player, host == null ? "localhost" : host, address, address);
        String refusal = Native.clientInfo(id, Abi.INFO_REFUSAL);
        if (refusal != null) {
            String[] parts = refusal.split("\n", 2);
            login.disallow(PlayerLoginEvent.Result.valueOf(parts[0]), Text.fromJson(parts[1]));
        }
        server.players().link(player);
        server.players().ask(id, () -> server.plugins().callEvent(login));
        if (login.getResult() == PlayerLoginEvent.Result.ALLOWED) {
            return null;
        }
        server.players().forget(id);
        return reasonJson(login.kickMessage());
    }

    private static String reasonJson(@Nullable Component reason) {
        return Text.toJson(reason != null ? reason : Component.translatable("multiplayer.disconnect.kicked"));
    }

    @Override
    public String commandList(int id) {
        return commandsFor(id);
    }

    @Override
    @SuppressWarnings("deprecation")
    public void pluginMessage(int id, String channel, byte[] data) {
        MagnetitePlayer player = server.players().get(id);
        if (player == null) {
            return;
        }
        if (channel.equals("minecraft:register") || channel.equals("minecraft:unregister")) {
            try {
                listChannels(player, channel.equals("minecraft:register"), data);
            } catch (RuntimeException e) {
                server.getLogger().log(Level.SEVERE, "Couldn't handle custom payload on channel " + channel, e);
                player.kick(Component.text("Invalid custom payload payload!"), PlayerKickEvent.Cause.INVALID_PAYLOAD);
            }
            return;
        }
        if (!server.getMessenger().getIncomingChannelRegistrations(channel).isEmpty()) {
            server.getMessenger().dispatchIncomingMessage(player.getConnection(), channel, data);
        }
    }

    // The register and unregister events fire once per changed channel.
    private static void listChannels(MagnetitePlayer player, boolean add, byte[] data) {
        for (String name : new String(data, StandardCharsets.US_ASCII).split("\0")) {
            if (name.isEmpty()) {
                continue;
            }
            if (add) {
                player.addChannel(name);
            } else {
                player.removeChannel(name);
            }
        }
    }

    @Override
    public void playerQuit(int id) {
        MagnetitePlayer player = server.players().get(id);
        if (player == null) {
            server.players().forget(id);
            return;
        }
        // Windows other players have open on this player end first.
        PluginMenu.leave((MenuTop) player.getInventory(), (MenuTop) player.getEnderChest());
        Component kicked = player.takeKickLeaveMessage();
        Notice notice = Notice.of(id, kicked != null ? kicked
                : Component.text(player.getName() + " left the game", NamedTextColor.YELLOW));
        PlayerQuitEvent event = new PlayerQuitEvent(player, notice.message(), quitReason(id));
        try {
            server.plugins().callEvent(event);
            notice.finish(server, id, event.quitMessage());
            // The own inventory closes last when the player leaves the world.
            server.plugins().callEvent(
                    new InventoryCloseEvent(player.inventoryView(), InventoryCloseEvent.Reason.UNLOADED));
        } finally {
            server.chat().quit(id);
            server.players().remove(player);
        }
    }

    // Rust records why the connection ended.
    private static PlayerQuitEvent.QuitReason quitReason(int id) {
        if (!HostCall.available()) {
            return PlayerQuitEvent.QuitReason.DISCONNECTED;
        }
        HostCall.Result r = HostCall.call(
                HostCall.QUIT_REASON, 0, new Wire.Writer().i32(id).toBytes());
        int code = r.ok() ? r.reader().i32() : 0;
        return switch (code) {
            case 1 -> PlayerQuitEvent.QuitReason.KICKED;
            case 2 -> PlayerQuitEvent.QuitReason.TIMED_OUT;
            case 3 -> PlayerQuitEvent.QuitReason.ERRONEOUS_STATE;
            default -> PlayerQuitEvent.QuitReason.DISCONNECTED;
        };
    }

    @Override
    public void playerMoves(int count, MemorySegment ids, MemorySegment moves, MemorySegment cancelled) {
        for (int i = 0; i < count; i++) {
            MagnetitePlayer player = server.players().getOrCreate(ids.getAtIndex(JAVA_INT, i));
            if (player == null) {
                continue;
            }
            World world = player.getWorld();
            long base = (long) i * NativeTable.MOVE_STRIDE;
            Location from = location(world, moves, base);
            Location to = location(world, moves, base + 5);
            PlayerMoveEvent event = new PlayerMoveEvent(player, from, to.clone());
            server.plugins().callEvent(event);
            boolean cancel = event.isCancelled();
            if (!cancel && !sameTarget(event.getTo(), to)) {
                // A listener redirected the move. Teleport there and drop the original move.
                player.teleportDirect(event.getTo());
                cancel = true;
            }
            if (cancel) {
                cancelled.set(JAVA_BYTE, i, (byte) 1);
            }
        }
    }

    private static Location location(World world, MemorySegment moves, long index) {
        return new Location(world,
                moves.getAtIndex(JAVA_DOUBLE, index),
                moves.getAtIndex(JAVA_DOUBLE, index + 1),
                moves.getAtIndex(JAVA_DOUBLE, index + 2),
                (float) moves.getAtIndex(JAVA_DOUBLE, index + 3),
                (float) moves.getAtIndex(JAVA_DOUBLE, index + 4));
    }

    private static boolean sameTarget(Location a, Location b) {
        return a.getWorld() == b.getWorld()
                && Double.compare(a.getX(), b.getX()) == 0
                && Double.compare(a.getY(), b.getY()) == 0
                && Double.compare(a.getZ(), b.getZ()) == 0
                && Float.compare(a.getYaw(), b.getYaw()) == 0
                && Float.compare(a.getPitch(), b.getPitch()) == 0;
    }

    /** Hands a chat line to the async chat pipeline. */
    @Override
    public int playerChat(int id, String message) {
        MagnetitePlayer player = server.players().getOrCreate(id);
        if (player == null) {
            return 1;
        }
        return server.chat().submit(player, message);
    }

    @Override
    public int playerCommand(int id, String command) {
        MagnetitePlayer player = server.players().getOrCreate(id);
        if (player == null) {
            return 1;
        }
        boolean nativeCommand = isNative(command);
        // The wire form has no leading slash.
        String line = "/" + (nativeCommand ? command.substring(1) : command);
        PlayerCommandPreprocessEvent event = new PlayerCommandPreprocessEvent(player, line,
                new LinkedHashSet<>(server.players().online()));
        server.plugins().callEvent(event);
        if (event.isCancelled()) {
            return CANCELLED;
        }
        String text = event.getMessage();
        boolean same = text.equals(line);
        if (text.startsWith("/")) {
            text = text.substring(1);
        }
        if (same && (nativeCommand || !hasJavaCommand(text))) {
            return 0;
        }
        server.getLogger().info(player.getName() + " issued server command: /" + text);
        server.runCommand(player, text);
        return 1;
    }

    // Rust runs a marked line when no listener stops or changes it.
    private static boolean isNative(String line) {
        return !line.isEmpty() && line.charAt(0) == NATIVE;
    }

    private boolean hasJavaCommand(String text) {
        String trimmed = text.stripLeading();
        int space = trimmed.indexOf(' ');
        String label = (space < 0 ? trimmed : trimmed.substring(0, space)).toLowerCase(Locale.ROOT);
        return !label.isEmpty() && VanillaCommand.notVanilla(server.getCommandMap().getCommand(label)) != null;
    }

    @Override
    public void shutdown() {
        server.stop();
    }

    // Commands, completion and the console.

    /** Leads a completion request that only asks the plugin command. */
    public static final char PLUGIN_ONLY = '\u0001';

    /** Leads a command line that a Rust plugin runs. */
    public static final char NATIVE = '\u0001';

    // The event id that asks a permission instead.
    private static final int HAS_PERMISSION = 511;

    /** The event id that asks for an account instead. It comes from network threads. */
    public static final int ACCOUNT = 512;

    // The answer for a player command a listener cancelled.
    private static final int CANCELLED = 2;

    /** Marks a vanilla label the player sees. */
    public static final char VISIBLE = '\u0001';

    /** Marks a vanilla label the player may run. */
    public static final char USABLE = '\u0002';

    /** The last line of a command list. */
    public static final String DECIDED = "\u0003";

    /** Leads the rights of the player in the list. */
    public static final char RIGHTS = '\u0005';

    /** The whole list while a worker still tells plugins about it. */
    public static final String WAITING = "\u0004";

    /** Lists what a player may see and run for the client command tree. */
    public String commandsFor(int playerId) {
        if (playerId < 0) {
            return consoleCommands();
        }
        MagnetitePlayer player = server.players().getOrCreate(playerId);
        if (player == null) {
            return "";
        }
        // Rust asks again after it changed operators.
        player.refreshOp();
        server.commands().announce();
        Map<String, Command> known = server.getCommandMap().getKnownCommands();
        Set<String> labels = new TreeSet<>();
        for (Map.Entry<String, Command> entry : known.entrySet()) {
            if (VanillaCommand.notVanilla(entry.getValue()) != null && entry.getValue().testPermissionSilent(player)
                    && !server.commands().hides(entry.getKey())) {
                labels.add(entry.getKey());
            }
        }
        List<VanillaCommands.Root> roots = VanillaCommands.roots();
        Set<String> usable = new TreeSet<>();
        if (!roots.isEmpty()) {
            int level = opLevel(player);
            for (VanillaCommands.Root root : roots) {
                if (known.get(root.label()) instanceof VanillaCommand && root.allowed(player, level)) {
                    usable.add(root.label());
                }
            }
            labels.addAll(usable);
        }
        if (AsyncPlayerSendCommandsEvent.getHandlerList().getRegisteredListeners().length == 0) {
            return listed(player, labels, usable, !roots.isEmpty(), null, Map.of());
        }
        // Listeners get the root on a worker first and then on the server thread.
        Map<String, CommandNode<CommandSourceStack>> placed = new HashMap<>();
        RootCommandNode<CommandSourceStack> root = server.commands().eventRoot(player, labels, placed);
        server.pool().workers().execute(() -> {
            server.plugins().callEvent(new AsyncPlayerSendCommandsEvent<>(player, root, false));
            server.onServerThread(() -> {
                if (player.isOnline()) {
                    server.plugins().callEvent(new AsyncPlayerSendCommandsEvent<>(player, root, true));
                    server.commands().finish(playerId, listed(player, labels, usable, !roots.isEmpty(), root, placed));
                }
                return null;
            });
        });
        return WAITING;
    }

    // Asks PlayerCommandSendEvent and writes the list. The root is null without listeners for it.
    private String listed(MagnetitePlayer player, Set<String> labels, Set<String> usable, boolean decided,
            RootCommandNode<CommandSourceStack> root, Map<String, CommandNode<CommandSourceStack>> placed) {
        int playerId = player.getEntityId();
        Map<String, Command> known = server.getCommandMap().getKnownCommands();
        Set<String> before = new HashSet<>(labels);
        if (PlayerCommandSendEvent.getHandlerList().getRegisteredListeners().length > 0) {
            server.plugins().callEvent(new PlayerCommandSendEvent(player, labels));
        }
        List<String> plugin = new ArrayList<>();
        List<String> seen = new ArrayList<>();
        if (root == null) {
            for (String label : labels) {
                if (usable.contains(label)) {
                    seen.add(VISIBLE + label);
                } else if (known.containsKey(label)) {
                    plugin.add(label);
                }
            }
            // Brigadier commands reach the client as real nodes.
            server.commands().sendTree(playerId, player, plugin);
        } else {
            server.commands().sendTree(playerId, root, eventLabels(root, before, labels, placed, usable, plugin, seen));
        }
        List<String> out = new ArrayList<>(plugin);
        out.add(RIGHTS + Integer.toString(VanillaRights.of(player)));
        out.addAll(seen);
        if (decided) {
            for (String label : usable) {
                out.add(USABLE + label);
            }
            out.add(DECIDED);
        }
        return String.join("\n", out);
    }

    // Sorts the root children after both events.
    private List<String> eventLabels(RootCommandNode<CommandSourceStack> root, Set<String> before,
            Set<String> after, Map<String, CommandNode<CommandSourceStack>> placed, Set<String> usable,
            List<String> plugin, List<String> seen) {
        Map<String, Command> known = Bukkit.getCommandMap().getKnownCommands();
        List<String> real = new ArrayList<>();
        for (CommandNode<CommandSourceStack> child : List.copyOf(root.getChildren())) {
            String label = child.getName();
            if (before.contains(label) && !after.contains(label)) {
                continue;
            }
            CommandNode<CommandSourceStack> original = placed.get(label);
            Command command = VanillaCommand.notVanilla(known.get(label));
            if (child == original && usable.contains(label)) {
                seen.add(VISIBLE + label);
                continue;
            }
            if (command != null) {
                plugin.add(label);
            }
            boolean greedy = child == original && command != null
                    && !server.commands().hasNodes(label, command)
                    && MagnetiteCommands.greedyForm(child);
            if (!greedy && child instanceof LiteralCommandNode<CommandSourceStack>) {
                real.add(label);
            }
        }
        return real;
    }

    // Java labels the console may use for completion.
    private String consoleCommands() {
        CommandSender console = server.getConsoleSender();
        Set<String> labels = new TreeSet<>();
        for (Map.Entry<String, Command> entry : server.getCommandMap().getKnownCommands().entrySet()) {
            if (VanillaCommand.notVanilla(entry.getValue()) != null && entry.getValue().testPermissionSilent(console)) {
                labels.add(entry.getKey());
            }
        }
        return String.join("\n", labels);
    }

    // The level Rust gives the player.
    private static int opLevel(MagnetitePlayer player) {
        int level = Native.opLevel(player.getEntityId());
        return level >= 0 ? level : player.isOp() ? 4 : 0;
    }

    /** Answers a completion request from Rust. */
    @Override
    public List<String> tabComplete(int playerId, String buffer) {
        CommandSender sender = playerId < 0 ? server.getConsoleSender() : server.players().getOrCreate(playerId);
        if (sender == null) {
            return List.of(DECIDED);
        }
        if (!buffer.isEmpty() && buffer.charAt(0) == PLUGIN_ONLY) {
            return pluginComplete(sender, buffer.substring(1));
        }
        return asyncComplete(sender, buffer);
    }

    /** Fires AsyncTabCompleteEvent for a command line. */
    public List<String> asyncComplete(CommandSender sender, String buffer) {
        String line = buffer.startsWith("/") ? buffer.substring(1) : buffer;
        if (AsyncTabCompleteEvent.getHandlerList().getRegisteredListeners().length == 0) {
            return List.of(DECIDED);
        }
        AsyncTabCompleteEvent event = new AsyncTabCompleteEvent(sender, "/" + line, true, null);
        server.plugins().callEventAnyThread(event);
        int start = line.lastIndexOf(' ') + 1;
        List<String> out = new ArrayList<>();
        out.add(USABLE + Integer.toString(start));
        if (event.isCancelled()) {
            return out;
        }
        if (!event.isHandled()) {
            return List.of(DECIDED);
        }
        String remaining = line.substring(start);
        for (AsyncTabCompleteEvent.Completion completion : event.completions()) {
            add(out, completion.suggestion(), completion.tooltip(), remaining);
        }
        return out;
    }

    /** Completes the plugin command at the start of a line. */
    public List<String> pluginComplete(CommandSender sender, String line) {
        if (ServerThread.isCurrent()) {
            return syncComplete(sender, line);
        }
        Future<List<String>> future = server.onServerThread(() -> syncComplete(sender, line));
        try {
            return future.get(5, TimeUnit.SECONDS);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            return List.of(DECIDED);
        } catch (Exception e) {
            server.getLogger().log(Level.WARNING, "Tab completion failed for " + sender.getName(), e);
            return List.of(DECIDED);
        }
    }

    private List<String> syncComplete(CommandSender sender, String line) {
        int space = line.indexOf(' ');
        if (space < 0) {
            return List.of(DECIDED);
        }
        String label = line.substring(0, space).toLowerCase(Locale.ROOT);
        Command target = VanillaCommand.notVanilla(server.getCommandMap().getCommand(label));
        if (target == null) {
            return List.of(DECIDED);
        }
        List<String> out = new ArrayList<>();
        String literal = server.commands().literal(label, target);
        if (literal != null) {
            // The dispatcher knows the literal.
            Suggestions found = server.commands().suggest(sender, literal + line.substring(space));
            out.add(USABLE + Integer.toString(found.getRange().getStart()));
            for (Suggestion s : found.getList()) {
                Message tip = s.getTooltip();
                add(out, s.getText(), tip == null ? null : ComponentMessages.component(tip), null);
            }
            return out;
        }
        int start = line.lastIndexOf(' ') + 1;
        out.add(USABLE + Integer.toString(start));
        if (!target.testPermissionSilent(sender)) {
            return out;
        }
        Location location = sender instanceof Player p ? p.getLocation() : null;
        String[] args = line.substring(space + 1).split(" ", -1);
        List<String> results = null;
        try {
            results = target.tabComplete(sender, label, args, location == null ? null : location.clone());
        } catch (RuntimeException e) {
            sender.sendMessage(Component.text("An internal error occurred while attempting to tab-complete this command",
                    NamedTextColor.RED));
            server.getLogger().log(Level.SEVERE, "Exception when " + sender.getName() + " attempted to tab complete "
                    + line.substring(space + 1), e);
        }
        if (sender instanceof Player player && TabCompleteEvent.getHandlerList().getRegisteredListeners().length > 0) {
            TabCompleteEvent event = new TabCompleteEvent(player, "/" + line,
                    results == null ? new ArrayList<>() : new ArrayList<>(results), true, location);
            server.plugins().callEvent(event);
            results = event.isCancelled() ? null : event.getCompletions();
        }
        if (results != null) {
            String remaining = line.substring(start);
            for (String text : results) {
                add(out, text, null, remaining);
            }
        }
        return out;
    }

    // Adds one completion line.
    private static void add(List<String> out, @Nullable String text, @Nullable Component tooltip,
            @Nullable String remaining) {
        if (text == null || text.isEmpty() || text.indexOf('\n') >= 0 || text.indexOf(VISIBLE) >= 0) {
            return;
        }
        if (text.equals(remaining) && !isInt(text)) {
            return;
        }
        out.add(tooltip == null ? text : text + VISIBLE + Text.toJson(tooltip));
    }

    private static boolean isInt(String text) {
        try {
            Integer.parseInt(text);
            return true;
        } catch (NumberFormatException e) {
            return false;
        }
    }

    /** Runs a command line as the console after ServerCommandEvent. */
    @Override
    public int consoleCommand(String given) {
        boolean nativeCommand = isNative(given);
        String line = nativeCommand ? given.substring(1) : given;
        // An RCON line gets the remote console sender and its own event.
        RemoteConsole rcon = RemoteConsole.running(server);
        CommandSender console = rcon != null ? rcon : server.getConsoleSender();
        ServerCommandEvent event = rcon != null
                ? new RemoteServerCommandEvent(rcon, line)
                : new ServerCommandEvent(console, line);
        server.plugins().callEvent(event);
        if (event.isCancelled()) {
            return 1;
        }
        String command = event.getCommand();
        if (command.equals(line) && (nativeCommand || !hasJavaCommand(command))) {
            return 0;
        }
        server.runCommand(console, command);
        return 1;
    }
}
