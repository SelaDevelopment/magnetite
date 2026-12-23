// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.inventory;

import dev.magnetite.bridge.vanilla.LiveMerchant;
import net.minecraft.world.inventory.MerchantContainer;
import net.minecraft.world.item.trading.MerchantOffer;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.Merchant;
import org.bukkit.inventory.MerchantInventory;
import org.bukkit.inventory.MerchantRecipe;
import org.jspecify.annotations.Nullable;

/** The cells of a trade. */
public class CraftInventoryMerchant extends CraftInventory implements MerchantInventory {

    private final net.minecraft.world.item.trading.Merchant merchant;
    private final MerchantContainer cells;

    /** Shows the cells of a merchant. */
    public CraftInventoryMerchant(net.minecraft.world.item.trading.Merchant merchant, MerchantContainer inventory) {
        super(inventory, InventoryType.MERCHANT);
        this.merchant = merchant;
        this.cells = inventory;
    }

    @Override
    public MerchantContainer getInventory() {
        return cells;
    }

    @Override
    public int getSelectedRecipeIndex() {
        MerchantOffer active = cells.getActiveOffer();
        return active == null ? 0 : Math.max(0, merchant.getOffers().indexOf(active));
    }

    @Override
    public @Nullable MerchantRecipe getSelectedRecipe() {
        MerchantOffer active = cells.getActiveOffer();
        return active == null ? null : LiveMerchant.recipe(active);
    }

    @Override
    public Merchant getMerchant() {
        return LiveMerchant.bukkit(merchant);
    }
}
