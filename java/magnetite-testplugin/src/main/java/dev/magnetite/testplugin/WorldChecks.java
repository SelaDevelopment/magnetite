package dev.magnetite.testplugin;

import java.util.concurrent.atomic.AtomicInteger;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.World;
import org.bukkit.WorldCreator;
import org.bukkit.WorldType;
import org.bukkit.block.Block;
import org.bukkit.command.CommandSender;
import org.bukkit.entity.Player;
import org.bukkit.event.EventHandler;
import org.bukkit.event.Listener;
import org.bukkit.event.world.WorldInitEvent;
import org.bukkit.event.world.WorldLoadEvent;
import org.bukkit.event.world.WorldUnloadEvent;

/** World creation, use and unloading checks behind the mt command. */
@SuppressWarnings("deprecation")
final class WorldChecks implements Listener {

    static final AtomicInteger INIT = new AtomicInteger();
    static final AtomicInteger LOAD = new AtomicInteger();
    static final AtomicInteger UNLOAD = new AtomicInteger();

    /** Counts world init events. */
    @EventHandler
    public void onInit(WorldInitEvent event) {
        INIT.incrementAndGet();
    }

    /** Counts world load events. */
    @EventHandler
    public void onLoad(WorldLoadEvent event) {
        LOAD.incrementAndGet();
    }

    /** Counts world unload events. */
    @EventHandler
    public void onUnload(WorldUnloadEvent event) {
        UNLOAD.incrementAndGet();
    }

    private static String events() {
        return "init=" + INIT.get() + " load=" + LOAD.get() + " unload=" + UNLOAD.get();
    }

    /** Runs a world check. */
    static boolean run(CommandSender sender, String sub, String[] args) {
        String name = args.length > 1 ? args[1] : "plugin_world";
        switch (sub) {
            case "wcreate" -> create(sender, name, args.length > 2 ? args[2] : "NORMAL",
                    args.length > 3 ? args[3] : "NORMAL");
            case "wtp" -> teleport(sender, name);
            case "wblock" -> block(sender, name);
            case "wunload" -> {
                boolean done = Bukkit.unloadWorld(name, true);
                sender.sendMessage("wunload " + done + " gone=" + (Bukkit.getWorld(name) == null) + " worlds="
                        + Bukkit.getWorlds().size() + " " + events());
            }
            default -> {
                return false;
            }
        }
        return true;
    }

    private static void create(CommandSender sender, String name, String env, String type) {
        World w = new WorldCreator(name)
                .environment(World.Environment.valueOf(env))
                .type(WorldType.valueOf(type))
                .seed(12345L)
                .createWorld();
        if (w == null) {
            sender.sendMessage("wcreate failed " + name);
            return;
        }
        Location spawn = w.getSpawnLocation();
        boolean same = Bukkit.getWorld(name) == w && Bukkit.getWorld(w.getUID()) == w
                && Bukkit.getWorlds().contains(w);
        sender.sendMessage("wcreate ok name=" + w.getName() + " key=" + w.getKey() + " env=" + w.getEnvironment()
                + " type=" + w.getWorldType() + " seed=" + w.getSeed() + " min=" + w.getMinHeight() + " max="
                + w.getMaxHeight() + " spawn=" + spawn.getBlockX() + "," + spawn.getBlockY() + "," + spawn.getBlockZ()
                + " same=" + same + " folder=" + w.getWorldFolder().getPath().replace('\\', '/') + " worlds="
                + Bukkit.getWorlds().size() + " " + events());
    }

    private static void teleport(CommandSender sender, String name) {
        World w = Bukkit.getWorld(name);
        if (!(sender instanceof Player p) || w == null) {
            sender.sendMessage("wtp failed " + name);
            return;
        }
        Location to = w.getSpawnLocation().add(0.5, 0, 0.5);
        boolean ok = p.teleport(to);
        sender.sendMessage("wtp " + ok + " to=" + to.getBlockX() + "," + to.getBlockY() + "," + to.getBlockZ());
    }

    // Reads a block next to the spawn, writes it and reads it back, then reads the ground below the spawn.
    private static void block(CommandSender sender, String name) {
        World w = Bukkit.getWorld(name);
        if (w == null) {
            sender.sendMessage("wblock failed " + name);
            return;
        }
        Location spawn = w.getSpawnLocation();
        Block b = w.getBlockAt(spawn.getBlockX() + 2, spawn.getBlockY() + 1, spawn.getBlockZ());
        Material before = b.getType();
        b.setType(Material.GOLD_BLOCK);
        Material ground = w.getBlockAt(spawn.getBlockX(), spawn.getBlockY() - 1, spawn.getBlockZ()).getType();
        sender.sendMessage("wblock before=" + before + " set=" + b.getType() + " ground=" + ground + " at=" + b.getX()
                + "," + b.getY()
                + "," + b.getZ() + " highest=" + w.getHighestBlockYAt(spawn.getBlockX(), spawn.getBlockZ()));
    }
}
