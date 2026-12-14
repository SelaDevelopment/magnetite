package dev.magnetite.testplugin;

import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicReference;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.serializer.plain.PlainTextComponentSerializer;
import net.kyori.adventure.title.Title;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.block.Block;
import org.bukkit.command.Command;
import org.bukkit.command.CommandExecutor;
import org.bukkit.command.CommandSender;
import org.bukkit.command.PluginCommand;
import org.bukkit.command.TabCompleter;
import org.bukkit.entity.Player;
import org.bukkit.event.EventHandler;
import org.bukkit.event.Listener;
import org.bukkit.event.block.BlockBreakEvent;
import org.bukkit.event.inventory.InventoryClickEvent;
import org.bukkit.event.player.AsyncPlayerChatEvent;
import org.bukkit.event.player.PlayerJoinEvent;
import org.bukkit.event.player.PlayerMoveEvent;
import org.bukkit.generator.BiomeProvider;
import org.bukkit.generator.ChunkGenerator;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.ItemStack;
import org.bukkit.plugin.java.JavaPlugin;

/** A plain Bukkit plugin that exercises the Magnetite bridge. */
@SuppressWarnings("deprecation")
public final class MagnetiteTestPlugin extends JavaPlugin implements Listener, CommandExecutor, TabCompleter {

    private static final String SERVER_THREAD = "Server thread";
    private static final int BENCH_CALLS = 100_000;
    private static final List<String> SUBCOMMANDS =
            List.of("announce", "async", "bench", "block", "count", "gui", "op", "ping", "timer", "title", "tp");

    private static final String GUI_TITLE = "Magnetite GUI";

    private final Map<String, Integer> joins = new HashMap<>();
    private int timerCount;

    /** Creates the plugin. The server calls this. */
    public MagnetiteTestPlugin() {
    }

    @Override
    public void onEnable() {
        checkThread("onEnable");
        getServer().getPluginManager().registerEvents(this, this);
        getServer().getPluginManager().registerEvents(new CoreListener(), this);
        getServer().getPluginManager().registerEvents(new WorldChecks(), this);
        getServer().getPluginManager().registerEvents(new PlayerEventChecks(), this);
        PluginCommand mt = getCommand("mt");
        if (mt == null) {
            getLogger().severe("Command mt is missing from plugin.yml");
        } else {
            mt.setExecutor(this);
            mt.setTabCompleter(this);
        }
        PluginCommand admin = getCommand("mtadmin");
        if (admin != null) {
            admin.setExecutor((sender, command, label, args) -> {
                sender.sendMessage("admin ok");
                return true;
            });
        }
        CommandChecks.register(this);
        ConsoleChecks.register(this);
        Bukkit.getScheduler().runTaskTimer(this, () -> {
            checkThread("timer");
            timerCount++;
        }, 20L, 20L);
        getLogger().info("MagnetiteTest enabled");
    }

    /** Cancels breaking gold blocks. */
    @EventHandler
    public void onBreak(BlockBreakEvent event) {
        checkThread("break");
        if (event.getBlock().getType() == Material.GOLD_BLOCK) {
            event.setCancelled(true);
            event.getPlayer().sendMessage("break cancelled");
        }
    }

    /** Cancels every click in the test menu. */
    @EventHandler
    public void onClick(InventoryClickEvent event) {
        checkThread("click");
        String title = PlainTextComponentSerializer.plainText()
                .serialize(event.getView().title());
        if (title.equals(GUI_TITLE)) {
            event.setCancelled(true);
            event.getWhoClicked().sendMessage("gui click slot " + event.getRawSlot());
        }
    }

    @Override
    public void onDisable() {
        checkThread("onDisable");
        getLogger().info("MagnetiteTest disabled");
    }

    private void checkThread(String where) {
        Thread current = Thread.currentThread();
        if (!Bukkit.isPrimaryThread() || !SERVER_THREAD.equals(current.getName())) {
            getLogger().severe("THREAD VIOLATION in " + where + " on " + current.getName());
        }
    }

    /** Greets the player and counts the join. */
    @EventHandler
    public void onJoin(PlayerJoinEvent event) {
        checkThread("join");
        Player player = event.getPlayer();
        joins.merge(player.getName(), 1, Integer::sum);
        player.sendMessage("Hello " + player.getName() + " from MagnetiteTest");
    }

    /** Cancels moves past x 200. */
    @EventHandler
    public void onMove(PlayerMoveEvent event) {
        checkThread("move");
        if (event.getTo().getX() > 200) {
            event.setCancelled(true);
        }
    }

    /** Blocks the word blocked and reformats everything else. */
    @EventHandler
    public void onChat(AsyncPlayerChatEvent event) {
        // Chat runs on an async chat thread.
        if (Bukkit.isPrimaryThread() || !event.isAsynchronous()) {
            getLogger().severe("THREAD VIOLATION in chat on " + Thread.currentThread().getName());
        }
        if (event.getMessage().startsWith("paper")) {
            return;
        }
        if (event.getMessage().equals("blocked")) {
            event.setCancelled(true);
        } else {
            event.setFormat("[MT] %s: %s");
        }
    }

    @Override
    public ChunkGenerator getDefaultWorldGenerator(String worldName, String id) {
        return GeneratorChecks.generator(id);
    }

    @Override
    public BiomeProvider getDefaultBiomeProvider(String worldName, String id) {
        return GeneratorChecks.biomes(id);
    }

    @Override
    public boolean onCommand(CommandSender sender, Command command, String label, String[] args) {
        checkThread("command");
        if (args.length == 0) {
            return false;
        }
        String sub = args[0].toLowerCase(Locale.ROOT);
        if (sub.equals("ping")) {
            sender.sendMessage("pong tick=" + Bukkit.getCurrentTick() + " thread=" + Thread.currentThread().getName()
                    + " primary=" + Bukkit.isPrimaryThread());
        } else if (sub.equals("tp")) {
            return teleport(sender, args);
        } else if (sub.equals("count")) {
            sender.sendMessage("count " + joins);
        } else if (sub.equals("timer")) {
            sender.sendMessage("timer " + timerCount);
        } else if (sub.equals("async")) {
            async(sender);
        } else if (sub.equals("bench")) {
            bench(sender);
        } else if (sub.equals("announce")) {
            String text = String.join(" ", List.of(args).subList(1, args.length));
            Bukkit.broadcastMessage("announce " + text + " from " + sender.getName());
        } else if (sub.equals("op")) {
            sender.sendMessage("op " + sender.isOp());
        } else if (sub.equals("title") && sender instanceof Player player) {
            player.showTitle(Title.title(Component.text("MT title"), Component.text("MT subtitle")));
            player.sendActionBar(Component.text("MT action bar"));
            sender.sendMessage("title sent");
        } else if (sub.equals("block") && sender instanceof Player player) {
            block(player);
        } else if (sub.equals("grant")) {
            CommandChecks.grant(this, sender, args);
        } else if (sub.equals("genworlds")) {
            GeneratorChecks.run(this, sender);
        } else if (sub.equals("worlddata")) {
            WorldDataChecks.run(this, sender);
        } else if (sub.equals("worldapi")) {
            WorldApiChecks.run(this, sender);
        } else if (sub.equals("worldqueries")) {
            WorldQueriesChecks.run(this, sender);
        } else if (sub.equals("mannequindragon")) {
            MannequinDragonChecks.run(this, sender);
        } else if (sub.equals("mobs")) {
            MobChecks.run(this, sender);
        } else if (sub.equals("entityapi")) {
            EntityApiChecks.run(this, sender);
        } else if (sub.equals("things")) {
            ThingChecks.run(this, sender);
        } else if (sub.equals("playerapi")) {
            PlayerApiChecks.run(this, sender);
        } else if (sub.equals("authlib")) {
            AuthlibChecks.run(this, sender);
        } else if (sub.equals("components")) {
            ComponentChecks.run(this, sender);
        } else if (sub.equals("serverapi")) {
            ServerApiChecks.run(this, sender, args);
        } else if (sub.equals("profiles")) {
            ProfileChecks.run(sender);
        } else if (sub.equals("link")) {
            LinkChecks.run(this, sender, args);
        } else if (sub.equals("hooks")) {
            HookChecks.run(this, sender, args);
        } else if (sub.equals("harm")) {
            HarmChecks.run(this, sender, args);
        } else if (sub.equals("states") && args.length > 1) {
            StateChecks.run(sender, args);
        } else if (sub.equals("internalapi")) {
            InternalApiChecks.run(this, sender);
        } else if (sub.equals("loot")) {
            LootChecks.run(this, sender, args);
        } else if (sub.equals("nmsitems")) {
            NmsItemChecks.run(this, sender);
        } else if (sub.equals("nms")) {
            NmsChecks.run(sender, args);
        } else if (sub.equals("gui") && sender instanceof Player player) {
            try {
                Inventory inventory = Bukkit.createInventory(null, 27, Component.text(GUI_TITLE));
                inventory.setItem(4, new ItemStack(Material.DIAMOND, 3));
                player.openInventory(inventory);
                sender.sendMessage("gui opened");
            } catch (Throwable e) {
                sender.sendMessage("gui failed " + e);
            }
        } else if (!CoreChecks.run(sender, sub, args)) {
            return false;
        }
        return true;
    }

    @Override
    public List<String> onTabComplete(CommandSender sender, Command command, String alias, String[] args) {
        checkThread("tab complete");
        if (args.length != 1) {
            return List.of();
        }
        String prefix = args[0].toLowerCase(Locale.ROOT);
        return SUBCOMMANDS.stream().filter(sub -> sub.startsWith(prefix)).toList();
    }

    private boolean teleport(CommandSender sender, String[] args) {
        if (args.length < 5) {
            return false;
        }
        Player target = Bukkit.getPlayerExact(args[1]);
        if (target == null) {
            sender.sendMessage("no player " + args[1]);
            return true;
        }
        double x;
        double y;
        double z;
        try {
            x = Double.parseDouble(args[2]);
            y = Double.parseDouble(args[3]);
            z = Double.parseDouble(args[4]);
        } catch (NumberFormatException e) {
            sender.sendMessage("bad coordinates");
            return true;
        }
        target.teleport(new Location(target.getWorld(), x, y, z));
        sender.sendMessage("moved " + target.getName() + " to " + target.getLocation().getX());
        return true;
    }

    // Reads the block below, writes one above and reads it back before the write is applied.
    private void block(Player player) {
        Location feet = player.getLocation();
        Block below = feet.clone().subtract(0, 1, 0).getBlock();
        Block above = feet.clone().add(0, 3, 0).getBlock();
        above.setType(Material.GOLD_BLOCK);
        player.sendMessage("block " + below.getType() + " then " + above.getType() + " at " + above.getX() + " "
                + above.getY() + " " + above.getZ() + " on " + Thread.currentThread().getName());
    }

    private void async(CommandSender sender) {
        Bukkit.getScheduler().runTaskAsynchronously(this, () -> {
            AtomicReference<String> ranOn = new AtomicReference<>();
            try {
                int count = Bukkit.getScheduler().callSyncMethod(this, () -> {
                    ranOn.set(Thread.currentThread().getName());
                    return Bukkit.getOnlinePlayers().size();
                }).get(30, TimeUnit.SECONDS);
                sender.sendMessage("async ok " + count + " " + ranOn.get());
            } catch (Exception e) {
                getLogger().severe("async failed " + e);
                sender.sendMessage("async failed " + e);
            }
        });
    }

    private void bench(CommandSender sender) {
        long sink = 0;
        long start = System.nanoTime();
        for (int i = 0; i < BENCH_CALLS; i++) {
            sink += Bukkit.getCurrentTick();
        }
        long elapsed = System.nanoTime() - start;
        sender.sendMessage(String.format(Locale.ROOT, "bench %.1f", elapsed / (double) BENCH_CALLS));
        if (sink == Long.MIN_VALUE) {
            getLogger().fine("unreachable");
        }
    }
}
