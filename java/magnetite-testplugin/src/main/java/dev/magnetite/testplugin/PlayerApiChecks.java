package dev.magnetite.testplugin;

import java.util.ArrayList;
import java.util.List;
import org.bukkit.Bukkit;
import org.bukkit.Keyed;
import org.bukkit.Material;
import org.bukkit.Statistic;
import org.bukkit.World;
import org.bukkit.command.CommandSender;
import org.bukkit.entity.Player;
import org.bukkit.inventory.ItemRarity;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.Merchant;
import org.bukkit.inventory.MerchantRecipe;
import org.bukkit.inventory.Recipe;
import org.bukkit.map.MapView;
import org.bukkit.plugin.java.JavaPlugin;

/** Player, server and item methods of the plain Bukkit API, behind mt playerapi. */
@SuppressWarnings("deprecation")
final class PlayerApiChecks {

    private PlayerApiChecks() {
    }

    /** Runs the checks. */
    static void run(JavaPlugin plugin, CommandSender sender) {
        if (!(sender instanceof Player p)) {
            sender.sendMessage("papi needs a player");
            return;
        }
        World w = p.getWorld();
        List<String> out = new ArrayList<>();
        try {
            p.setFireTicks(60);
            p.setFreezeTicks(30);
            p.lockFreezeTicks(true);
            p.setMaximumAir(400);
            p.setGlowing(true);
            p.setInvulnerable(true);
            p.setStatistic(Statistic.JUMP, 5);
            p.incrementStatistic(Statistic.JUMP, 2);
            p.setCooldown(Material.ENDER_PEARL, 40);
            p.setPlayerListOrder(3);
            p.setSaturatedRegenRate(5);
            p.setArrowsInBody(2, false);
            p.setPlayerTime(6000, false);
            out.add("papi time " + p.getPlayerTime());
            out.add("papi food " + Material.BREAD.asItemType().isEdible() + " "
                    + Material.COAL.asItemType().getBurnDuration() + " "
                    + (Material.NETHER_STAR.asItemType().getItemRarity() == ItemRarity.RARE));
            ItemStack sword = Bukkit.getItemFactory().enchantItem(new ItemStack(Material.DIAMOND_SWORD), 30, false);
            out.add("papi enchanted " + !sword.getEnchantments().isEmpty());
            ItemStack named = new ItemStack(Material.DIAMOND, 3);
            var json = Bukkit.getUnsafe().serializeItemAsJson(named);
            ItemStack back = Bukkit.getUnsafe().deserializeItemFromJson(json);
            out.add("papi json " + json.get("id").getAsString() + " " + back.getAmount());
            Merchant shop = Bukkit.createMerchant("Shop");
            shop.setRecipes(List.of(new MerchantRecipe(new ItemStack(Material.EMERALD), 5)));
            out.add("papi merchant " + shop.getRecipeCount());
            out.add("papi tickrate " + Bukkit.getServerTickManager().getTickRate());
            Recipe planks = Bukkit.getCraftingRecipe(new ItemStack[] {new ItemStack(Material.OAK_LOG), null, null, null},
                    w);
            out.add("papi craft " + (planks instanceof Keyed k ? k.getKey() : "none"));
            MapView map = Bukkit.createMap(w);
            out.add("papi map " + (Bukkit.getMap(map.getId()) == map) + " " + map.getScale());
        } catch (Throwable t) {
            out.add("papi failed " + t);
        }
        for (String line : out) {
            sender.sendMessage(line);
        }
        Bukkit.getScheduler().runTaskLater(plugin, () -> {
            List<String> later = new ArrayList<>();
            try {
                later.add("papi fire " + (p.getFireTicks() > 50 && p.getFireTicks() <= 60));
                later.add("papi freeze " + p.getFreezeTicks() + " " + p.isFreezeTickingLocked());
                later.add("papi flags " + p.isGlowing() + " " + p.isInvulnerable() + " " + p.getMaximumAir());
                later.add("papi stat " + p.getStatistic(Statistic.JUMP));
                int cooldown = p.getCooldown(Material.ENDER_PEARL);
                later.add("papi cooldown " + (cooldown > 30 && cooldown <= 40));
                later.add("papi order " + p.getPlayerListOrder() + " " + p.getSaturatedRegenRate() + " "
                        + p.getArrowsInBody());
            } catch (Throwable t) {
                later.add("papi failed " + t);
            }
            for (String line : later) {
                sender.sendMessage(line);
            }
            sender.sendMessage("papi done");
        }, 2);
    }
}
