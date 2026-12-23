package dev.magnetite.bridge.vanilla;

import java.util.ArrayList;
import java.util.List;
import java.util.Optional;
import net.minecraft.core.component.DataComponentExactPredicate;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.sounds.SoundEvents;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.trading.ItemCost;
import net.minecraft.world.item.trading.Merchant;
import net.minecraft.world.item.trading.MerchantOffer;
import net.minecraft.world.item.trading.MerchantOffers;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.bukkit.craftbukkit.inventory.CraftItemStack;
import org.bukkit.inventory.MerchantRecipe;
import org.jspecify.annotations.Nullable;

/** The Minecraft side of a merchant a plugin made. */
public final class LiveMerchant implements Merchant {

    private final org.bukkit.inventory.Merchant bukkit;

    /** Creates the merchant. */
    public LiveMerchant(org.bukkit.inventory.Merchant bukkit) {
        this.bukkit = bukkit;
    }

    private static ItemCost cost(org.bukkit.inventory.ItemStack stack) {
        ItemStack made = CraftItemStack.asNMSCopy(stack);
        return new ItemCost(made.typeHolder(), made.getCount(),
                DataComponentExactPredicate.allOf(made.getComponents().filter(made::hasNonDefault)));
    }

    /** Returns the Bukkit side of a Minecraft merchant. */
    public static org.bukkit.inventory.Merchant bukkit(Merchant merchant) {
        if (merchant instanceof LiveMerchant live) {
            return live.bukkit;
        }
        if (merchant instanceof Entity entity && LiveEntity.bukkit(entity) instanceof org.bukkit.inventory.Merchant found) {
            return found;
        }
        throw new IllegalArgumentException("Only villagers and merchants of plugins have a Bukkit side");
    }

    private static MerchantOffer offer(MerchantRecipe recipe) {
        List<org.bukkit.inventory.ItemStack> paid = recipe.getIngredients();
        Optional<ItemCost> second = paid.size() < 2 || paid.get(1).isEmpty() ? Optional.empty()
                : Optional.of(cost(paid.get(1)));
        MerchantOffer made = new MerchantOffer(cost(paid.getFirst()), second,
                CraftItemStack.asNMSCopy(recipe.getResult()), recipe.getUses(), recipe.getMaxUses(),
                recipe.getVillagerExperience(), recipe.getPriceMultiplier(), recipe.getDemand());
        made.setSpecialPriceDiff(recipe.getSpecialPrice());
        if (!recipe.hasExperienceReward()) {
            WorldLevel.set(MerchantOffer.class, "rewardExp", made, false);
        }
        return made;
    }

    /** Returns the Bukkit recipe of an offer. */
    public static MerchantRecipe recipe(MerchantOffer offer) {
        MerchantRecipe made = new MerchantRecipe(CraftItemStack.asBukkitCopy(offer.getResult()), offer.getUses(),
                offer.getMaxUses(), offer.shouldRewardExp(), offer.getXp(), offer.getPriceMultiplier(),
                offer.getDemand(), offer.getSpecialPriceDiff());
        made.addIngredient(CraftItemStack.asBukkitCopy(offer.getBaseCostA()));
        if (!offer.getCostB().isEmpty()) {
            made.addIngredient(CraftItemStack.asBukkitCopy(offer.getCostB()));
        }
        return made;
    }

    @Override
    public void setTradingPlayer(@Nullable Player player) {
        throw new UnsupportedOperationException("Open the merchant for the player instead");
    }

    @Override
    public @Nullable Player getTradingPlayer() {
        return bukkit.getTrader() instanceof CraftPlayer trader ? trader.getHandle() : null;
    }

    @Override
    public MerchantOffers getOffers() {
        MerchantOffers out = new MerchantOffers();
        bukkit.getRecipes().forEach(recipe -> out.add(offer(recipe)));
        return out;
    }

    @Override
    public void overrideOffers(MerchantOffers offers) {
        List<MerchantRecipe> out = new ArrayList<>();
        offers.forEach(offer -> out.add(recipe(offer)));
        bukkit.setRecipes(out);
    }

    @Override
    public void notifyTrade(MerchantOffer offer) {
        offer.increaseUses();
    }

    @Override
    public void notifyTradeUpdated(ItemStack stack) {
        // A plugin merchant makes no sound.
    }

    @Override
    public int getVillagerXp() {
        return 0;
    }

    @Override
    public void overrideXp(int xp) {
        // A plugin merchant has no experience.
    }

    @Override
    public boolean showProgressBar() {
        return false;
    }

    @Override
    public SoundEvent getNotifyTradeSound() {
        return SoundEvents.VILLAGER_YES;
    }

    @Override
    public boolean isClientSide() {
        return false;
    }

    @Override
    public boolean stillValid(Player player) {
        return getTradingPlayer() == player;
    }
}
