package dev.magnetite.bridge.inventory;

import java.util.Arrays;
import java.util.function.Consumer;
import java.util.function.Supplier;
import org.bukkit.entity.HumanEntity;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.PlayerInventory;

/** Stacks whose edits reach the place they came from. */
public final class LiveStack {

    private LiveStack() {
    }

    /** Makes edits of a stack reach its place while the place still holds it. */
    public static ItemStack tie(ItemStack stack, Supplier<ItemStack> place, Consumer<ItemStack> write) {
        if (stack instanceof MagnetiteItemStack live) {
            byte[][] last = {ItemCodec.encode(live)};
            live.keptBy(() -> {
                byte[] now = ItemCodec.encode(live);
                if (!Arrays.equals(now, last[0]) && Arrays.equals(ItemCodec.encode(place.get()), last[0])) {
                    last[0] = now;
                    write.accept(live);
                }
            });
        }
        return stack;
    }

    /** Returns the live stack in a hand when it is the one of an event. */
    public static ItemStack held(HumanEntity player, boolean offHand, ItemStack told) {
        PlayerInventory inventory = player.getInventory();
        ItemStack live = offHand ? inventory.getItemInOffHand() : inventory.getItemInMainHand();
        return live.equals(told) ? live : told;
    }
}
