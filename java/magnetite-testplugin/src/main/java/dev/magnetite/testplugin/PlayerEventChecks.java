package dev.magnetite.testplugin;

import io.papermc.paper.event.player.PlayerArmSwingEvent;
import net.kyori.adventure.text.Component;
import org.bukkit.Material;
import org.bukkit.event.EventHandler;
import org.bukkit.event.Listener;
import org.bukkit.event.player.PlayerAdvancementDoneEvent;
import org.bukkit.event.player.PlayerChangedMainHandEvent;
import org.bukkit.event.player.PlayerLevelChangeEvent;
import org.bukkit.event.player.PlayerLocaleChangeEvent;
import org.bukkit.event.player.PlayerRecipeDiscoverEvent;
import org.bukkit.event.player.PlayerSwapHandItemsEvent;
import org.bukkit.event.player.PlayerToggleFlightEvent;
import org.bukkit.inventory.ItemStack;

/** Listeners for the player action events Rust fires. */
@SuppressWarnings("deprecation")
final class PlayerEventChecks implements Listener {

    private static boolean on() {
        return CoreListener.FLAGS.getOrDefault("pevents", false);
    }

    /** Refuses every flight toggle. */
    @EventHandler
    public void onFlight(PlayerToggleFlightEvent event) {
        if (on()) {
            event.setCancelled(true);
            event.getPlayer().sendMessage("pe flight " + event.isFlying());
        }
    }

    /** Refuses every arm swing. */
    @EventHandler
    public void onSwing(PlayerArmSwingEvent event) {
        if (on()) {
            event.setCancelled(true);
            event.getPlayer().sendMessage("pe swing " + event.getHand());
        }
    }

    /** Puts a diamond in the main hand instead of the off hand item. */
    @EventHandler
    public void onSwap(PlayerSwapHandItemsEvent event) {
        if (on()) {
            event.getPlayer().sendMessage("pe swap " + event.getMainHandItem().getType() + " "
                    + event.getOffHandItem().getType());
            event.setMainHandItem(new ItemStack(Material.DIAMOND));
        }
    }

    /** Hides the recipe toast. */
    @EventHandler
    public void onRecipe(PlayerRecipeDiscoverEvent event) {
        if (on()) {
            event.shouldShowNotification(false);
            event.getPlayer().sendMessage("pe recipe " + event.getRecipe());
        }
    }

    /** Replaces the advancement announcement. */
    @EventHandler
    public void onAdvancement(PlayerAdvancementDoneEvent event) {
        if (on()) {
            event.message(Component.text("pe advancement " + event.getAdvancement().getKey()));
        }
    }

    /** Reports a level change. */
    @EventHandler
    public void onLevel(PlayerLevelChangeEvent event) {
        if (on()) {
            event.getPlayer().sendMessage("pe level " + event.getOldLevel() + " " + event.getNewLevel()
                    + " now " + event.getPlayer().getLevel());
        }
    }

    /** Reports a locale change before it applies. */
    @EventHandler
    public void onLocale(PlayerLocaleChangeEvent event) {
        if (on()) {
            event.getPlayer().sendMessage("pe locale " + event.getLocale() + " was "
                    + event.getPlayer().getLocale());
        }
    }

    /** Reports a main hand change. */
    @EventHandler
    public void onHand(PlayerChangedMainHandEvent event) {
        if (on()) {
            event.getPlayer().sendMessage("pe hand " + event.getNewMainHand());
        }
    }
}
