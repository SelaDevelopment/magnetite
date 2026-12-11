package dev.magnetite.testplugin;

import java.util.concurrent.atomic.AtomicInteger;
import org.bukkit.event.EventHandler;
import org.bukkit.event.Listener;
import org.bukkit.event.player.PlayerChangedWorldEvent;
import org.bukkit.event.world.ChunkLoadEvent;

/** Listeners for the core API checks. */
@SuppressWarnings("deprecation")
final class CoreListener implements Listener {

    static final AtomicInteger CHUNKS = new AtomicInteger();
    static volatile boolean DROPS;
    static volatile boolean CANCEL_SPAWN;
    static volatile boolean CANCEL_CRAFT;
    static volatile boolean PREPARE;
    static final java.util.Map<String, Boolean> FLAGS = new java.util.concurrent.ConcurrentHashMap<>();

    private static boolean on(String flag) {
        return FLAGS.getOrDefault(flag, false);
    }

    /** Empties the block list of an entity explosion when asked to. */
    @EventHandler
    public void onExplode(org.bukkit.event.entity.EntityExplodeEvent event) {
        if (on("explode")) {
            org.bukkit.Bukkit.broadcastMessage("explode entity " + event.blockList().size());
            event.blockList().clear();
        }
    }

    /** Empties the block list of a block explosion when asked to. */
    @EventHandler
    public void onBlockExplode(org.bukkit.event.block.BlockExplodeEvent event) {
        if (on("explode")) {
            org.bukkit.Bukkit.broadcastMessage("explode block " + event.blockList().size());
            event.blockList().clear();
        }
    }

    /** Swaps the smelting result when asked to. */
    @EventHandler
    public void onSmelt(org.bukkit.event.inventory.FurnaceSmeltEvent event) {
        if (on("smelt")) {
            event.setResult(new org.bukkit.inventory.ItemStack(org.bukkit.Material.DIAMOND));
        }
    }

    /** Cancels hopper moves when asked to. */
    @EventHandler
    public void onMove(org.bukkit.event.inventory.InventoryMoveItemEvent event) {
        if (on("move")) {
            event.setCancelled(true);
        }
    }

    /** Replaces the crafter result when asked to. */
    @EventHandler
    public void onCrafter(org.bukkit.event.block.CrafterCraftEvent event) {
        org.bukkit.Bukkit.broadcastMessage("crafter " + event.getResult().getType());
        if (on("crafter")) {
            event.setResult(new org.bukkit.inventory.ItemStack(org.bukkit.Material.DIAMOND, 2));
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
    public void onDeath(org.bukkit.event.entity.EntityDeathEvent event) {
        org.bukkit.Bukkit.broadcastMessage("mobdeath " + event.getEntity().getType() + " dead="
                + event.getEntity().isDead());
    }

    /** Replaces the drops of a dying mob when asked to. */
    @EventHandler
    public void onDrops(org.bukkit.event.entity.EntityDeathEvent event) {
        if (DROPS && !(event.getEntity() instanceof org.bukkit.entity.Player)) {
            event.getDrops().clear();
            event.getDrops().add(new org.bukkit.inventory.ItemStack(org.bukkit.Material.DIAMOND, 3));
            event.setDroppedExp(0);
            org.bukkit.block.Block below = event.getEntity().getLocation().subtract(0, 1, 0).getBlock();
            org.bukkit.Bukkit.broadcastMessage("handlerdrops " + below.getType() + " "
                    + below.getDrops(new org.bukkit.inventory.ItemStack(org.bukkit.Material.IRON_PICKAXE)).size());
        }
    }

    /** Cancels summoned mobs when asked to. */
    @EventHandler
    public void onSpawn(org.bukkit.event.entity.CreatureSpawnEvent event) {
        if (CANCEL_SPAWN && event.getSpawnReason() == org.bukkit.event.entity.CreatureSpawnEvent.SpawnReason.COMMAND) {
            event.setCancelled(true);
            org.bukkit.Bukkit.broadcastMessage("spawncancel " + event.getEntityType() + " "
                    + event.getSpawnReason());
        }
    }

    /** Swaps a plank result for sticks when asked to. */
    @EventHandler
    public void onPrepare(org.bukkit.event.inventory.PrepareItemCraftEvent event) {
        org.bukkit.inventory.ItemStack r = event.getInventory().getResult();
        if (PREPARE && r != null && r.getType() == org.bukkit.Material.OAK_PLANKS) {
            event.getInventory().setResult(new org.bukkit.inventory.ItemStack(org.bukkit.Material.STICK, 7));
        }
    }

    /** Cancels crafting when asked to. */
    @EventHandler
    public void onCraft(org.bukkit.event.inventory.CraftItemEvent event) {
        if (CANCEL_CRAFT) {
            event.setCancelled(true);
            org.bukkit.Bukkit.broadcastMessage("craftcancel " + event.getInventory().getResult());
        }
    }

    /** Reports damage to a mob. */
    @EventHandler
    public void onDamage(org.bukkit.event.entity.EntityDamageEvent event) {
        if (!(event.getEntity() instanceof org.bukkit.entity.Player)) {
            org.bukkit.Bukkit.broadcastMessage("mobdamage " + event.getEntityType());
        }
    }

    /** Counts loaded chunks. */
    @EventHandler
    public void onChunk(ChunkLoadEvent event) {
        CHUNKS.incrementAndGet();
    }
}
