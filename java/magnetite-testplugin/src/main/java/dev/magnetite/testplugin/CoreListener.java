package dev.magnetite.testplugin;

import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicInteger;
import org.bukkit.Bukkit;
import org.bukkit.Material;
import org.bukkit.block.Block;
import org.bukkit.entity.Player;
import org.bukkit.event.EventHandler;
import org.bukkit.event.Listener;
import org.bukkit.event.block.BlockExplodeEvent;
import org.bukkit.event.block.CrafterCraftEvent;
import org.bukkit.event.entity.CreatureSpawnEvent;
import org.bukkit.event.entity.EntityDamageEvent;
import org.bukkit.event.entity.EntityDeathEvent;
import org.bukkit.event.entity.EntityExplodeEvent;
import org.bukkit.event.inventory.CraftItemEvent;
import org.bukkit.event.inventory.FurnaceSmeltEvent;
import org.bukkit.event.inventory.InventoryMoveItemEvent;
import org.bukkit.event.inventory.PrepareItemCraftEvent;
import org.bukkit.event.player.PlayerChangedWorldEvent;
import org.bukkit.event.world.ChunkLoadEvent;
import org.bukkit.inventory.ItemStack;

/** Listeners for the core API checks. */
@SuppressWarnings("deprecation")
final class CoreListener implements Listener {

    static final AtomicInteger CHUNKS = new AtomicInteger();
    static volatile boolean DROPS;
    static volatile boolean CANCEL_SPAWN;
    static volatile boolean CANCEL_CRAFT;
    static volatile boolean PREPARE;
    static final Map<String, Boolean> FLAGS = new ConcurrentHashMap<>();

    private static boolean on(String flag) {
        return FLAGS.getOrDefault(flag, false);
    }

    /** Empties the block list of an entity explosion when asked to. */
    @EventHandler
    public void onExplode(EntityExplodeEvent event) {
        if (on("explode")) {
            Bukkit.broadcastMessage("explode entity " + event.blockList().size());
            event.blockList().clear();
        }
    }

    /** Empties the block list of a block explosion when asked to. */
    @EventHandler
    public void onBlockExplode(BlockExplodeEvent event) {
        if (on("explode")) {
            Bukkit.broadcastMessage("explode block " + event.blockList().size());
            event.blockList().clear();
        }
    }

    /** Swaps the smelting result when asked to. */
    @EventHandler
    public void onSmelt(FurnaceSmeltEvent event) {
        if (on("smelt")) {
            event.setResult(new ItemStack(Material.DIAMOND));
        }
    }

    /** Cancels hopper moves when asked to. */
    @EventHandler
    public void onMove(InventoryMoveItemEvent event) {
        if (on("move")) {
            event.setCancelled(true);
        }
    }

    /** Replaces the crafter result when asked to. */
    @EventHandler
    public void onCrafter(CrafterCraftEvent event) {
        Bukkit.broadcastMessage("crafter " + event.getResult().getType());
        if (on("crafter")) {
            event.setResult(new ItemStack(Material.DIAMOND, 2));
        }
    }

    /** Tells the player which worlds it moved between. */
    @EventHandler
    public void onChanged(PlayerChangedWorldEvent event) {
        event.getPlayer().sendMessage("changedworld from " + event.getFrom().getName() + " to "
                + event.getPlayer().getWorld().getName());
    }

    /** Reports the death of a mob. */
    @EventHandler
    public void onDeath(EntityDeathEvent event) {
        Bukkit.broadcastMessage("mobdeath " + event.getEntity().getType() + " dead="
                + event.getEntity().isDead());
    }

    /** Replaces the drops of a dying mob when asked to. */
    @EventHandler
    public void onDrops(EntityDeathEvent event) {
        if (DROPS && !(event.getEntity() instanceof Player)) {
            event.getDrops().clear();
            event.getDrops().add(new ItemStack(Material.DIAMOND, 3));
            event.setDroppedExp(0);
            Block below = event.getEntity().getLocation().subtract(0, 1, 0).getBlock();
            Bukkit.broadcastMessage("handlerdrops " + below.getType() + " "
                    + below.getDrops(new ItemStack(Material.IRON_PICKAXE)).size());
        }
    }

    /** Cancels summoned mobs when asked to. */
    @EventHandler
    public void onSpawn(CreatureSpawnEvent event) {
        if (CANCEL_SPAWN && event.getSpawnReason() == CreatureSpawnEvent.SpawnReason.COMMAND) {
            event.setCancelled(true);
            Bukkit.broadcastMessage("spawncancel " + event.getEntityType() + " "
                    + event.getSpawnReason());
        }
    }

    /** Swaps a plank result for sticks when asked to. */
    @EventHandler
    public void onPrepare(PrepareItemCraftEvent event) {
        ItemStack r = event.getInventory().getResult();
        if (PREPARE && r != null && r.getType() == Material.OAK_PLANKS) {
            event.getInventory().setResult(new ItemStack(Material.STICK, 7));
        }
    }

    /** Cancels crafting when asked to. */
    @EventHandler
    public void onCraft(CraftItemEvent event) {
        if (CANCEL_CRAFT) {
            event.setCancelled(true);
            Bukkit.broadcastMessage("craftcancel " + event.getInventory().getResult());
        }
    }

    /** Reports damage to a mob. */
    @EventHandler
    public void onDamage(EntityDamageEvent event) {
        if (!(event.getEntity() instanceof Player)) {
            Bukkit.broadcastMessage("mobdamage " + event.getEntityType());
        }
    }

    /** Counts loaded chunks. */
    @EventHandler
    public void onChunk(ChunkLoadEvent event) {
        CHUNKS.incrementAndGet();
    }
}
