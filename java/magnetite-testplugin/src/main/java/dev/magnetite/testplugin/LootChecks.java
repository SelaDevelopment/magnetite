package dev.magnetite.testplugin;

import com.destroystokyo.paper.event.player.PlayerAdvancementCriterionGrantEvent;
import io.papermc.paper.loot.LootContextKeys;
import io.papermc.paper.math.Position;
import java.util.Arrays;
import java.util.Collection;
import java.util.List;
import java.util.Random;
import java.util.concurrent.CopyOnWriteArrayList;
import org.bukkit.Bukkit;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.advancement.Advancement;
import org.bukkit.block.Block;
import org.bukkit.block.BlockState;
import org.bukkit.block.Chest;
import org.bukkit.command.CommandSender;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Player;
import org.bukkit.event.EventHandler;
import org.bukkit.event.Listener;
import org.bukkit.event.world.LootGenerateEvent;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.ItemStack;
import org.bukkit.loot.LootContext;
import org.bukkit.loot.LootTable;
import org.bukkit.plugin.Plugin;

/** Loot table rolls, the loot event and the criterion grant event behind the mt loot command. */
final class LootChecks implements Listener {

    private static final List<String> SEEN = new CopyOnWriteArrayList<>();
    private static boolean registered;

    /** Runs a loot subcommand, on registers the listeners, roll rolls a table, peek reads a chest, drops rolls a block and anything else dumps the records. */
    static void run(Plugin plugin, CommandSender sender, String[] args) {
        String sub = args.length > 1 ? args[1] : "";
        if (sub.equals("on")) {
            if (!registered) {
                Bukkit.getPluginManager().registerEvents(new LootChecks(), plugin);
                registered = true;
            }
            SEEN.clear();
            sender.sendMessage("loot on");
        } else if (sub.equals("roll")) {
            sender.sendMessage("loot " + roll());
        } else if (sub.equals("peek") && args.length > 4) {
            sender.sendMessage("loot " + peek(Bukkit.getWorlds().getFirst().getBlockAt(Integer.parseInt(args[2]),
                    Integer.parseInt(args[3]), Integer.parseInt(args[4]))));
        } else if (sub.equals("drops") && args.length > 4 && sender instanceof Player p) {
            Block block = Bukkit.getWorlds().getFirst().getBlockAt(Integer.parseInt(args[2]),
                    Integer.parseInt(args[3]), Integer.parseInt(args[4]));
            sender.sendMessage("loot " + total(block.getDrops()) + " " + total(block.getDrops(null, p)));
        } else if (sub.equals("done") && sender instanceof Player p) {
            sender.sendMessage("loot " + done(p, "story/mine_stone") + " " + done(p, "story/smelt_iron"));
        } else {
            sender.sendMessage("loot " + String.join(" | ", SEEN));
            SEEN.clear();
        }
    }

    private static boolean done(Player p, String key) {
        Advancement adv = Bukkit.getAdvancement(NamespacedKey.minecraft(key));
        return adv != null && p.getAdvancementProgress(adv).isDone();
    }

    private static int total(Collection<ItemStack> items) {
        int total = 0;
        for (ItemStack s : items) {
            total += s == null ? 0 : s.getAmount();
        }
        return total;
    }

    // Reads a sealed chest whole, then one slot of it and whole again.
    private static String peek(Block block) {
        if (!(block.getState() instanceof Chest chest)) {
            return "no chest";
        }
        Inventory items = chest.getBlockInventory();
        int before = total(Arrays.asList(items.getContents()));
        items.getItem(26);
        return before + " " + total(Arrays.asList(items.getContents()));
    }

    // Rolls with one random twice, fills a plugin inventory and reads the context keys of a block table.
    private static String roll() {
        LootTable chest = Bukkit.getLootTable(NamespacedKey.minecraft("chests/simple_dungeon"));
        LootTable stone = Bukkit.getLootTable(NamespacedKey.minecraft("blocks/stone"));
        if (chest == null || stone == null) {
            return "no tables";
        }
        Random random = new Random(5);
        LootContext context = LootContext.builder(Bukkit.getWorlds().getFirst())
                .with(LootContextKeys.ORIGIN, Position.fine(0.5, 64, 0.5)).withRandom(random).build();
        int first = total(chest.populateLoot(context));
        int second = total(chest.populateLoot(context));
        Inventory box = Bukkit.createInventory(null, 27);
        chest.fillInventory(box, context);
        String missing = "none";
        try {
            stone.populateLoot(context);
        } catch (IllegalArgumentException e) {
            missing = e.getMessage().contains("minecraft:tool") ? "tool" : e.getMessage();
        }
        LootContext block = context.toBuilder().with(LootContextKeys.TOOL, ItemStack.of(Material.IRON_PICKAXE))
                .with(LootContextKeys.BLOCK_DATA, Material.STONE.createBlockData()).build();
        Collection<ItemStack> dropped = stone.populateLoot(block);
        return first + " " + second + " " + total(Arrays.asList(box.getStorageContents())) + " " + random.nextLong() + " "
                + missing + " " + dropped.iterator().next().getType() + " " + chest.requiredContextKeys().size() + " "
                + chest.isValidContext(context) + " " + stone.isValidContext(context);
    }

    /** Puts a bedrock block into every fill. */
    @EventHandler
    public void onLoot(LootGenerateEvent event) {
        Entity who = event.getEntity();
        Object holder = event.getInventoryHolder();
        String kind = holder instanceof BlockState b ? b.getType().name()
                : holder instanceof Entity e ? e.getType().name() : "none";
        Random random = event.getLootContext().getRandom();
        boolean drawn = random != null && random.nextInt(10) < 10;
        SEEN.add(event.getLootTable().getKey().getKey() + " " + event.isPlugin() + " "
                + (who == null ? "nobody" : who.getName()) + " " + kind + " " + drawn);
        event.getLoot().add(ItemStack.of(Material.BEDROCK));
    }

    /** Refuses one criterion. */
    @EventHandler
    public void onGrant(PlayerAdvancementCriterionGrantEvent event) {
        SEEN.add("grant " + event.getAdvancement().getKey().getKey() + " " + event.getCriterion());
        event.setCancelled(event.getAdvancement().getKey().getKey().equals("story/mine_stone"));
    }
}
