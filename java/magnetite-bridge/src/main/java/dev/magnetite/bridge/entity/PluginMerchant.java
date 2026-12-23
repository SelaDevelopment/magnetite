package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.vanilla.LiveMerchant;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import net.kyori.adventure.text.Component;
import org.bukkit.craftbukkit.inventory.CraftMerchant;
import org.bukkit.entity.HumanEntity;
import org.bukkit.entity.Player;
import org.bukkit.inventory.MerchantRecipe;
import org.jspecify.annotations.Nullable;

/** A plugin merchant. */
public final class PluginMerchant implements CraftMerchant {

    // Server call sub operation that hands over the trades of plugin merchant menus.
    private static final int MERCHANT_TRADES = 11;
    // Merchants by the entity id of the player trading with them.
    private static final Map<Integer, PluginMerchant> TRADING = new ConcurrentHashMap<>();

    private final Component title;
    private final List<MerchantRecipe> recipes = Collections.synchronizedList(new ArrayList<>());
    private volatile @Nullable Player trader;
    // True once Rust showed the menu open.
    private volatile boolean seenOpen;

    /** Creates a merchant. */
    public PluginMerchant(Component title) {
        this.title = title;
    }

    /** The title of the trading menu. */
    public Component title() {
        return title;
    }

    /** Records who trades now. */
    public void trader(Player player) {
        trader = player;
        seenOpen = false;
        TRADING.put(player.getEntityId(), this);
    }

    /** Counts the trades made in plugin merchant menus. */
    public static void tick() {
        if (TRADING.isEmpty() || !HostCall.available()) {
            return;
        }
        Wire.Writer w = new Wire.Writer().i32(MERCHANT_TRADES).i32(TRADING.size());
        for (Integer id : TRADING.keySet()) {
            w.i32(id);
        }
        HostCall.Result r = HostCall.call(HostCall.SERVER, 0, w.toBytes());
        if (r.ok()) {
            apply(r.reader());
        }
    }

    /** Applies a trades call answer. */
    static void apply(Wire.Reader in) {
        int n = in.i32();
        for (int i = 0; i < n; i++) {
            int player = in.i32();
            boolean open = in.i32() != 0;
            int count = in.i32();
            PluginMerchant merchant = TRADING.get(player);
            for (int t = 0; t < count; t++) {
                int offer = in.i32();
                boolean counts = in.i32() != 0;
                int max = in.i32();
                if (merchant != null) {
                    merchant.traded(offer, counts, max);
                }
            }
            if (merchant == null) {
                continue;
            }
            if (open) {
                merchant.seenOpen = true;
            } else if (merchant.seenOpen) {
                // Nobody trades any more.
                TRADING.remove(player, merchant);
                Player p = merchant.trader;
                if (p != null && p.getEntityId() == player) {
                    merchant.trader = null;
                }
            }
        }
    }

    /** Counts one trade of an offer. */
    void traded(int offer, boolean counts, int max) {
        synchronized (recipes) {
            if (offer < 0 || offer >= recipes.size()) {
                return;
            }
            MerchantRecipe recipe = recipes.get(offer);
            if (counts) {
                recipe.setUses(recipe.getUses() + 1);
            }
            if (max >= 0) {
                recipe.setMaxUses(max);
            }
        }
    }

    /** The plugin merchant a player trades with now. */
    public static @Nullable PluginMerchant tradingWith(Player player) {
        PluginMerchant m = TRADING.get(player.getEntityId());
        Player p = m == null ? null : m.trader;
        return p != null && p.getEntityId() == player.getEntityId() ? m : null;
    }

    @Override
    public net.minecraft.world.item.trading.Merchant getMerchant() {
        return new LiveMerchant(this);
    }

    @Override
    public List<MerchantRecipe> getRecipes() {
        synchronized (recipes) {
            return Collections.unmodifiableList(new ArrayList<>(recipes));
        }
    }

    @Override
    public void setRecipes(List<MerchantRecipe> list) {
        synchronized (recipes) {
            recipes.clear();
            recipes.addAll(list);
        }
    }

    @Override
    public MerchantRecipe getRecipe(int i) {
        return recipes.get(i);
    }

    @Override
    public void setRecipe(int i, MerchantRecipe recipe) {
        recipes.set(i, recipe);
    }

    @Override
    public int getRecipeCount() {
        return recipes.size();
    }

    @Override
    public boolean isTrading() {
        return getTrader() != null;
    }

    @Override
    public @Nullable HumanEntity getTrader() {
        Player p = trader;
        if (p != null && !p.isOnline()) {
            trader = null;
            TRADING.remove(p.getEntityId(), this);
            return null;
        }
        return p;
    }
}
