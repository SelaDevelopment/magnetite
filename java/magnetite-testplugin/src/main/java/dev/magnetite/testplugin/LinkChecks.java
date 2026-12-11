package dev.magnetite.testplugin;

import com.destroystokyo.paper.profile.PlayerProfile;
import com.destroystokyo.paper.profile.ProfileProperty;
import java.util.ArrayList;
import java.util.List;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.block.Block;
import org.bukkit.block.Sign;
import org.bukkit.block.sign.Side;
import org.bukkit.command.CommandSender;
import org.bukkit.entity.Player;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.Merchant;
import org.bukkit.inventory.MerchantRecipe;
import org.bukkit.plugin.java.JavaPlugin;

/** Profile, simulation distance, plugin merchant and block update checks behind mt link. */
@SuppressWarnings("deprecation")
final class LinkChecks {

    // The merchant of the last run, so a later run reads its uses.
    private static volatile Merchant shop;

    private LinkChecks() {
    }

    /** Runs the checks. */
    static void run(JavaPlugin plugin, CommandSender sender, String[] args) {
        if (!(sender instanceof Player p)) {
            sender.sendMessage("link needs a player");
            return;
        }
        if (args.length > 1 && args[1].equals("uses")) {
            Merchant m = shop;
            sender.sendMessage("link uses " + (m == null ? -1 : m.getRecipe(0).getUses()));
            return;
        }
        List<String> out = new ArrayList<>();
        Block block = p.getLocation().getBlock().getRelative(3, 0, 0);
        try {
            PlayerProfile profile = p.getPlayerProfile();
            profile.setProperty(new ProfileProperty("textures", "mt-skin", "mt-signature"));
            p.setPlayerProfile(profile);
            boolean kept = p.getPlayerProfile().getProperties().stream()
                    .anyMatch(x -> x.getName().equals("textures") && x.getValue().equals("mt-skin"));
            out.add("link profile " + kept + " " + p.getPlayerProfile().getName().equals(p.getName()));
            out.add("link proxy " + p.getHAProxyAddress());
            p.setSimulationDistance(5);
            Merchant m = Bukkit.createMerchant(Component.text("Link shop"));
            m.setRecipes(List.of(new MerchantRecipe(new ItemStack(Material.DIAMOND), 0, 3, false)));
            MerchantRecipe recipe = m.getRecipe(0);
            recipe.addIngredient(new ItemStack(Material.EMERALD));
            shop = m;
            p.getInventory().setItem(0, new ItemStack(Material.EMERALD, 5));
            p.openMerchant(m, true);
            out.add("link merchant " + m.isTrading());
            block.setType(Material.OAK_SIGN);
        } catch (Throwable t) {
            out.add("link failed " + t);
        }
        for (String line : out) {
            sender.sendMessage(line);
        }
        Bukkit.getScheduler().runTaskLater(plugin, () -> {
            try {
                sender.sendMessage("link sim " + p.getSimulationDistance());
                // Like CraftPlayer the client gets the snapshot, the block keeps its text.
                Sign sign = (Sign) block.getState();
                sign.getSide(Side.FRONT).line(0, Component.text("Snap"));
                Location at = block.getLocation();
                p.sendBlockUpdate(at, sign);
                Sign live = (Sign) block.getState();
                sender.sendMessage("link snapshot " + live.getSide(Side.FRONT).line(0).equals(Component.empty()));
            } catch (Throwable t) {
                sender.sendMessage("link failed " + t);
            }
            sender.sendMessage("link done");
        }, 2);
    }
}
