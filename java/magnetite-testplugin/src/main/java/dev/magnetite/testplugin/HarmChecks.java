package dev.magnetite.testplugin;

import java.util.List;
import java.util.concurrent.CopyOnWriteArrayList;
import org.bukkit.Bukkit;
import org.bukkit.block.Block;
import org.bukkit.block.BlockState;
import org.bukkit.command.CommandSender;
import org.bukkit.damage.DamageSource;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Player;
import org.bukkit.event.EventHandler;
import org.bukkit.event.Listener;
import org.bukkit.event.block.BlockExplodeEvent;
import org.bukkit.event.entity.EntityDamageByBlockEvent;
import org.bukkit.event.entity.EntityDamageByEntityEvent;
import org.bukkit.event.entity.EntityDamageEvent;
import org.bukkit.event.entity.PlayerDeathEvent;
import org.bukkit.plugin.Plugin;

/** Records what plugins learn about every hit behind the mt harm command. */
final class HarmChecks implements Listener {

    private static final List<String> SEEN = new CopyOnWriteArrayList<>();
    private static boolean registered;

    /** Runs a harm subcommand, on registers the listeners and anything else dumps the records. */
    static void run(Plugin plugin, CommandSender sender, String[] args) {
        if (args.length > 1 && args[1].equals("on")) {
            if (!registered) {
                Bukkit.getPluginManager().registerEvents(new HarmChecks(), plugin);
                registered = true;
            }
            SEEN.clear();
            sender.sendMessage("harm on");
            return;
        }
        sender.sendMessage("harm " + String.join(" | ", SEEN));
        SEEN.clear();
    }

    private static String name(Entity entity) {
        return entity == null ? "none" : entity.getType().toString();
    }

    private static String place(Block block) {
        return block == null ? "none"
                : block.getType() + " " + block.getX() + " " + block.getY() + " " + block.getZ();
    }

    private static String lost(BlockState state) {
        return state == null ? "none" : state.getType() + " " + state.getX() + " " + state.getY() + " "
                + state.getZ();
    }

    private static String from(EntityDamageEvent event) {
        if (event instanceof EntityDamageByBlockEvent by) {
            return "block " + place(by.getDamager()) + " lost " + lost(by.getDamagerBlockState());
        }
        return event instanceof EntityDamageByEntityEvent by ? "entity " + name(by.getDamager()) : "nothing";
    }

    /** Records the cause, the damage type and what dealt a hit, once for each kind of hit. */
    @EventHandler
    public void onHit(EntityDamageEvent event) {
        DamageSource source = event.getDamageSource();
        String line = name(event.getEntity()) + " " + event.getCause() + " "
                + source.getDamageType().getKey().getKey() + " by " + from(event) + " direct "
                + name(source.getDirectEntity()) + " behind " + name(source.getCausingEntity());
        if (!SEEN.contains(line)) {
            SEEN.add(line);
        }
    }

    /** Records what blew up. */
    @EventHandler
    public void onBlast(BlockExplodeEvent event) {
        SEEN.add("blast " + lost(event.getExplodedBlockState()));
    }

    /** Records what killed a player and that its last hit matches. */
    @EventHandler
    public void onDeath(PlayerDeathEvent event) {
        Player player = event.getPlayer();
        EntityDamageEvent last = player.getLastDamageCause();
        SEEN.add("died " + event.getDamageSource().getDamageType().getKey().getKey() + " after "
                + (last == null ? "none" : last.getCause()));
    }
}
