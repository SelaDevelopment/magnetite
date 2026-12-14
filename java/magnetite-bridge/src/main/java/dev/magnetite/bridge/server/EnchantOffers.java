package dev.magnetite.bridge.server;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.inventory.ItemCodec;
import io.papermc.paper.registry.RegistryAccess;
import io.papermc.paper.registry.RegistryKey;
import org.bukkit.NamespacedKey;
import org.bukkit.enchantments.Enchantment;
import org.bukkit.enchantments.EnchantmentOffer;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** Rolls enchanting table offers through the item host call, with the code of the Rust table menu. */
final class EnchantOffers {

    private static final int ENCHANT_OFFERS = 17;

    private EnchantOffers() {
    }

    /** Rolls the offers of a table, a row without an offer is null. */
    static @Nullable EnchantmentOffer[] roll(ItemStack stack, int seed, int bookshelves, int amount) {
        @Nullable EnchantmentOffer[] offers = new EnchantmentOffer[amount];
        HostCall.Result r = HostCall.call(HostCall.ITEM, 0, new Wire.Writer().i32(ENCHANT_OFFERS)
                .bytes(ItemCodec.encode(stack)).i32(seed).i32(bookshelves).i32(amount).toBytes());
        if (!r.ok()) {
            return offers;
        }
        Wire.Reader in = r.reader();
        int rows = in.i32();
        for (int i = 0; i < rows && i < amount; i++) {
            int cost = in.i32();
            String name = in.text();
            int level = in.i32();
            NamespacedKey key = name.isEmpty() ? null : NamespacedKey.fromString(name);
            Enchantment enchantment = key == null ? null : RegistryAccess.registryAccess().getRegistry(RegistryKey.ENCHANTMENT).get(key);
            if (enchantment != null) {
                offers[i] = new EnchantmentOffer(enchantment, level, cost);
            }
        }
        return offers;
    }
}
