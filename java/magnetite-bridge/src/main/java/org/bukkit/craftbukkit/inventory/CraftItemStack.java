package org.bukkit.craftbukkit.inventory;

import dev.magnetite.bridge.inventory.MagnetiteItemStack;
import dev.magnetite.bridge.inventory.StackMirror;
import dev.magnetite.bridge.vanilla.Items;
import io.papermc.paper.datacomponent.DataComponentType;
import io.papermc.paper.inventory.tooltip.TooltipContext;
import io.papermc.paper.persistence.PersistentDataContainerView;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.function.Consumer;
import java.util.function.Function;
import java.util.function.Predicate;
import net.kyori.adventure.text.Component;
import net.minecraft.world.item.ItemInstance;
import net.minecraft.world.item.ItemStackTemplate;
import org.bukkit.Material;
import org.bukkit.configuration.serialization.DelegateDeserialization;
import org.bukkit.enchantments.Enchantment;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Player;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.meta.ItemMeta;
import org.bukkit.material.MaterialData;
import org.bukkit.persistence.PersistentDataContainer;
import org.jspecify.annotations.Nullable;

/** A Bukkit view of a Minecraft stack. */
@DelegateDeserialization(ItemStack.class)
@SuppressWarnings({"deprecation", "removal"})
public final class CraftItemStack extends ItemStack implements StackMirror {

    /** The custom data key that holds plugin data. */
    public static final String PDC_CUSTOM_DATA_KEY = "PublicBukkitValues";

    /** The Minecraft stack behind this one. */
    public net.minecraft.world.item.@Nullable ItemStack handle;

    private byte @Nullable [] seen;
    private @Nullable MagnetiteItemStack view;

    private CraftItemStack(net.minecraft.world.item.@Nullable ItemStack handle) {
        this.handle = handle == null || handle.isEmpty() ? null : handle;
    }

    // Conversions

    /** Returns the stack behind a mirror. */
    public static net.minecraft.world.item.ItemStack unwrap(ItemStack bukkit) {
        if (bukkit instanceof CraftItemStack mirror) {
            net.minecraft.world.item.ItemStack held = mirror.handle;
            return held == null ? net.minecraft.world.item.ItemStack.EMPTY : held;
        }
        return Items.toMinecraft(bukkit);
    }

    /** Makes a Minecraft stack with the same item, count and components. */
    public static net.minecraft.world.item.ItemStack asNMSCopy(@Nullable ItemStack original) {
        return original instanceof CraftItemStack ? unwrap(original).copy() : Items.toMinecraft(original);
    }

    /** Makes a Minecraft stack of each Bukkit stack. */
    public static List<net.minecraft.world.item.ItemStack> asNMSCopy(List<? extends ItemStack> originals) {
        return originals.stream().map(CraftItemStack::asNMSCopy).toList();
    }

    /** Makes a template of a stack that is not empty. */
    public static ItemStackTemplate asTemplate(ItemStack bukkit) {
        return ItemStackTemplate.fromNonEmptyStack(unwrap(bukkit));
    }

    /** Makes a Bukkit stack that shares nothing with the Minecraft one. */
    public static ItemStack asBukkitCopy(@Nullable ItemInstance original) {
        return switch (original) {
            case null -> Items.toBukkit(new byte[0]);
            case net.minecraft.world.item.ItemStack stack -> Items.toBukkit(Items.bytes(stack));
            case ItemStackTemplate template -> Items.toBukkit(Items.bytes(template.create()));
            default -> throw new IllegalArgumentException("Not an item stack, " + original.getClass().getName());
        };
    }

    /** Makes a Bukkit stack whose changes reach the Minecraft one. */
    public static ItemStack asBukkitMirror(net.minecraft.world.item.@Nullable ItemStack original) {
        return new CraftItemStack(original);
    }

    /** Returns a stack itself or a mirror of a copy of it. */
    public static CraftItemStack getCraftStack(ItemStack bukkit) {
        return bukkit instanceof CraftItemStack mirror ? mirror : asCraftCopy(bukkit);
    }

    /** Makes a copy with a Minecraft stack behind it. */
    public static CraftItemStack asCraftCopy(ItemStack original) {
        return new CraftItemStack(asNMSCopy(original));
    }

    /** Makes a stack whose changes reach the Minecraft one. */
    public static CraftItemStack asCraftMirror(net.minecraft.world.item.@Nullable ItemStack original) {
        return new CraftItemStack(original);
    }

    /** Returns a copy of the meta of a Minecraft stack. */
    public static ItemMeta getItemMeta(net.minecraft.world.item.@Nullable ItemStack item) {
        return new CraftItemStack(item).getItemMeta();
    }

    /** Sets the meta of a Minecraft stack in place. */
    public static boolean setItemMeta(net.minecraft.world.item.@Nullable ItemStack item, @Nullable ItemMeta itemMeta) {
        return item != null && new CraftItemStack(item).setItemMeta(itemMeta);
    }

    // The mirror

    @Override
    public MagnetiteItemStack view() {
        byte[] now = Items.bytes(handle);
        MagnetiteItemStack known = view;
        if (known == null || !Arrays.equals(now, seen)) {
            known = Items.toBukkit(now);
            view = known;
            seen = now;
        }
        return known;
    }

    // Runs a change on the view and carries the outcome over to the Minecraft stack.
    private <T> T change(Function<MagnetiteItemStack, T> edit) {
        MagnetiteItemStack shown = view();
        view = null;
        T result = edit.apply(shown);
        net.minecraft.world.item.ItemStack wanted = Items.toMinecraft(shown);
        if (handle != null && !wanted.isEmpty()) {
            handle = Items.update(handle, wanted);
        }
        return result;
    }

    private void edit(Consumer<MagnetiteItemStack> edit) {
        change(shown -> {
            edit.accept(shown);
            return true;
        });
    }

    @Override
    public Material getType() {
        return view().getType();
    }

    @Override
    public void setType(Material type) {
        if (type.isAir()) {
            handle = null;
        } else if (handle == null) {
            handle = Items.toMinecraft(new MagnetiteItemStack(type, 1));
        } else {
            edit(s -> s.setType(type));
        }
    }

    @Override
    public ItemStack withType(Material type) {
        CraftItemStack copy = clone();
        copy.setType(type);
        return copy;
    }

    @Override
    public int getAmount() {
        net.minecraft.world.item.ItemStack held = handle;
        return held == null ? 0 : held.getCount();
    }

    @Override
    public void setAmount(int amount) {
        net.minecraft.world.item.ItemStack held = handle;
        if (held != null) {
            held.setCount(amount);
            if (amount == 0) {
                handle = null;
            }
        }
    }

    @Override
    public boolean isEmpty() {
        net.minecraft.world.item.ItemStack held = handle;
        return held == null || held.isEmpty();
    }

    @Override
    public int getMaxStackSize() {
        net.minecraft.world.item.ItemStack held = handle;
        return held == null ? 0 : held.getMaxStackSize();
    }

    @Override
    public short getDurability() {
        return view().getDurability();
    }

    @Override
    public void setDurability(short durability) {
        edit(s -> s.setDurability(durability));
    }

    @Override
    public @Nullable MaterialData getData() {
        return view().getData();
    }

    @Override
    public void setData(@Nullable MaterialData data) {
        edit(s -> s.setData(data));
    }

    @Override
    public ItemMeta getItemMeta() {
        return view().getItemMeta();
    }

    @Override
    public boolean hasItemMeta() {
        return view().hasItemMeta();
    }

    @Override
    public boolean setItemMeta(@Nullable ItemMeta itemMeta) {
        return change(s -> s.setItemMeta(itemMeta));
    }

    @Override
    public boolean containsEnchantment(Enchantment ench) {
        return view().containsEnchantment(ench);
    }

    @Override
    public int getEnchantmentLevel(Enchantment ench) {
        return view().getEnchantmentLevel(ench);
    }

    @Override
    public Map<Enchantment, Integer> getEnchantments() {
        return view().getEnchantments();
    }

    @Override
    public void addUnsafeEnchantment(Enchantment ench, int level) {
        edit(s -> s.addUnsafeEnchantment(ench, level));
    }

    @Override
    public int removeEnchantment(Enchantment ench) {
        return change(s -> s.removeEnchantment(ench));
    }

    @Override
    public void removeEnchantments() {
        edit(MagnetiteItemStack::removeEnchantments);
    }

    @Override
    public PersistentDataContainerView getPersistentDataContainer() {
        return view().getPersistentDataContainer();
    }

    @Override
    public boolean editPersistentDataContainer(Consumer<PersistentDataContainer> consumer) {
        return change(s -> s.editPersistentDataContainer(consumer));
    }

    @Override
    public <T> @Nullable T getData(DataComponentType.Valued<T> type) {
        return view().getData(type);
    }

    @Override
    public <T> void setData(DataComponentType.Valued<T> type, T value) {
        edit(s -> s.setData(type, value));
    }

    @Override
    public void setData(DataComponentType.NonValued type) {
        edit(s -> s.setData(type));
    }

    @Override
    public boolean hasData(DataComponentType type) {
        return view().hasData(type);
    }

    @Override
    public Set<DataComponentType> getDataTypes() {
        return view().getDataTypes();
    }

    @Override
    public void unsetData(DataComponentType type) {
        edit(s -> s.unsetData(type));
    }

    @Override
    public void resetData(DataComponentType type) {
        edit(s -> s.resetData(type));
    }

    @Override
    public boolean isDataOverridden(DataComponentType type) {
        return view().isDataOverridden(type);
    }

    @Override
    public void copyDataFrom(ItemStack source, Predicate<DataComponentType> filter) {
        edit(s -> s.copyDataFrom(source, filter));
    }

    @Override
    public boolean matchesWithoutData(ItemStack item, Set<DataComponentType> exclude, boolean ignoreCount) {
        return view().matchesWithoutData(item, exclude, ignoreCount);
    }

    @Override
    public boolean isRepairableBy(ItemStack repairMaterial) {
        return view().isRepairableBy(repairMaterial);
    }

    @Override
    public int getMaxItemUseDuration(LivingEntity entity) {
        return view().getMaxItemUseDuration(entity);
    }

    @Override
    public List<Component> computeTooltipLines(TooltipContext tooltipContext, @Nullable Player player) {
        return view().computeTooltipLines(tooltipContext, player);
    }

    @Override
    public String translationKey() {
        return view().translationKey();
    }

    @Override
    public Component effectiveName() {
        return view().effectiveName();
    }

    @Override
    public Map<String, Object> serialize() {
        return view().serialize();
    }

    @Override
    public byte[] serializeAsBytes() {
        return view().serializeAsBytes();
    }

    @Override
    public boolean isSimilar(@Nullable ItemStack stack) {
        return view().isSimilar(stack);
    }

    @Override
    public boolean equals(@Nullable Object obj) {
        return obj == this || view().equals(obj);
    }

    @Override
    public int hashCode() {
        return view().hashCode();
    }

    @Override
    public CraftItemStack clone() {
        net.minecraft.world.item.ItemStack held = handle;
        return new CraftItemStack(held == null ? null : held.copy());
    }
}
