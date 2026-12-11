package dev.magnetite.bridge.world;

import java.util.Collection;
import java.util.Random;
import org.bukkit.NamespacedKey;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.ItemStack;
import org.bukkit.loot.LootContext;
import org.bukkit.loot.LootTable;
import org.jspecify.annotations.Nullable;

/** A loot table known by its key, which rolling from plugin code does not support yet. */
public record KeyLootTable(NamespacedKey key) implements LootTable {

    @Override
    public NamespacedKey getKey() {
        return key;
    }

    @Override
    public Collection<ItemStack> populateLoot(@Nullable Random random, LootContext context) {
        throw dev.magnetite.bridge.registry.Unimplemented.of("LootTable.populateLoot");
    }

    @Override
    public void fillInventory(Inventory inventory, @Nullable Random random, LootContext context) {
        throw dev.magnetite.bridge.registry.Unimplemented.of("LootTable.fillInventory");
    }
}
