package dev.magnetite.bridge.vanilla;

import com.google.common.cache.CacheBuilder;
import com.google.common.cache.CacheLoader;
import com.google.common.cache.LoadingCache;
import java.util.List;
import java.util.function.Supplier;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.component.TypedDataComponent;
import net.minecraft.util.HashOps;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.ContainerSynchronizer;
import net.minecraft.world.item.ItemStack;

/** Takes what menus without a window tell. */
public abstract class SilentMenus implements ContainerSynchronizer {

    private static final int KEPT = 256;

    /** Returns the hashes that clients work out for item components. */
    public static LoadingCache<TypedDataComponent<?>, Integer> hashes(Supplier<? extends HolderLookup.Provider> registries) {
        return CacheBuilder.newBuilder().maximumSize(KEPT).build(CacheLoader.from(c -> hash(registries.get(), c)));
    }

    private static int hash(HolderLookup.Provider registries, TypedDataComponent<?> component) {
        return component.encodeValue(registries.createSerializationContext(HashOps.CRC32C_INSTANCE))
                .getOrThrow().asInt();
    }

    @Override
    public void sendInitialData(AbstractContainerMenu menu, List<ItemStack> items, ItemStack carried, int[] data) {
        // The menu has no window.
    }

    @Override
    public void sendSlotChange(AbstractContainerMenu menu, int slot, ItemStack stack) {
        // The menu has no window.
    }

    @Override
    public void sendCarriedChange(AbstractContainerMenu menu, ItemStack stack) {
        // The menu has no window.
    }

    @Override
    public void sendDataChange(AbstractContainerMenu menu, int id, int value) {
        // The menu has no window.
    }
}
