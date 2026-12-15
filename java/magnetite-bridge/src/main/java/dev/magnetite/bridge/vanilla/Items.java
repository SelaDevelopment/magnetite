package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.inventory.MagnetiteItemStack;
import io.netty.buffer.ByteBuf;
import io.netty.buffer.ByteBufUtil;
import io.netty.buffer.Unpooled;
import io.papermc.paper.adventure.PaperAdventure;
import io.papermc.paper.inventory.tooltip.TooltipContext;
import java.util.List;
import net.kyori.adventure.text.Component;
import net.minecraft.core.component.DataComponentPatch;
import net.minecraft.core.component.DataComponentType;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.TooltipFlag;
import org.bukkit.Material;
import org.jspecify.annotations.Nullable;

/** Converts stacks between Bukkit and Minecraft through the network form both sides know. */
public final class Items {

    private Items() {
    }

    /** Makes a Minecraft stack of a Bukkit one, the shared empty stack for nothing. */
    public static ItemStack toMinecraft(org.bukkit.inventory.@Nullable ItemStack stack) {
        return toMinecraft(ItemCodec.encode(stack));
    }

    /** Makes a Minecraft stack of the network form, the shared empty stack for nothing. */
    public static ItemStack toMinecraft(byte[] bytes) {
        if (bytes.length == 0) {
            return ItemStack.EMPTY;
        }
        return ItemStack.OPTIONAL_STREAM_CODEC.decode(buffer(Unpooled.wrappedBuffer(bytes)));
    }

    /** Returns the network form of a Minecraft stack. */
    public static byte[] bytes(@Nullable ItemStack stack) {
        if (stack == null || stack.isEmpty()) {
            return new byte[0];
        }
        ByteBuf out = Unpooled.buffer();
        ItemStack.OPTIONAL_STREAM_CODEC.encode(buffer(out), stack);
        return ByteBufUtil.getBytes(out);
    }

    /** Makes a Bukkit stack of the network form, an air stack for nothing. */
    public static MagnetiteItemStack toBukkit(byte[] bytes) {
        MagnetiteItemStack stack = ItemCodec.decode(bytes);
        return stack == null ? new MagnetiteItemStack(Material.AIR, 0) : stack;
    }

    /** Changes a stack to equal another and returns it, or the other one when the item differs. */
    public static ItemStack update(@Nullable ItemStack held, ItemStack wanted) {
        if (held == null || held.isEmpty() || held.getItem() != wanted.getItem()) {
            return wanted;
        }
        DataComponentPatch.SplitResult old = held.getComponentsPatch().split();
        old.added().keySet().forEach(type -> reset(held, type));
        old.removed().forEach(type -> reset(held, type));
        held.applyComponents(wanted.getComponentsPatch());
        held.setCount(wanted.getCount());
        return held;
    }

    /** Returns the tooltip of a stack, attribute lines as they read without a player. */
    public static List<Component> tooltip(org.bukkit.inventory.ItemStack stack, TooltipContext context) {
        TooltipFlag.Default flag = context.isAdvanced() ? TooltipFlag.ADVANCED : TooltipFlag.NORMAL;
        if (context.isCreative()) {
            flag = flag.asCreative();
        }
        Item.TooltipContext registries = Item.TooltipContext.of(VanillaRuntime.registries());
        return toMinecraft(stack).getTooltipLines(registries, null, flag).stream()
                .map(PaperAdventure::asAdventure).toList();
    }

    private static <T> void reset(ItemStack stack, DataComponentType<T> type) {
        stack.set(type, stack.getPrototype().get(type));
    }

    private static RegistryFriendlyByteBuf buffer(ByteBuf bytes) {
        return new RegistryFriendlyByteBuf(bytes, VanillaRuntime.registries());
    }
}
