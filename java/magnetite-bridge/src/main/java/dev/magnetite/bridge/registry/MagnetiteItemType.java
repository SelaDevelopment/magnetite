package dev.magnetite.bridge.registry;

import com.google.common.collect.ImmutableMultimap;
import com.google.common.collect.Multimap;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.base.AbstractItemType;
import dev.magnetite.bridge.inventory.ItemDefaults;
import dev.magnetite.bridge.inventory.MagnetiteItemStack;
import io.papermc.paper.datacomponent.DataComponentType;
import io.papermc.paper.datacomponent.DataComponentTypes;
import io.papermc.paper.datacomponent.item.ItemAttributeModifiers;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.tag.TagKey;
import java.util.Locale;
import java.util.Set;
import java.util.function.Consumer;
import net.kyori.adventure.key.Key;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.World;
import org.bukkit.attribute.Attribute;
import org.bukkit.attribute.AttributeModifier;
import org.bukkit.block.BlockType;
import org.bukkit.inventory.CreativeCategory;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemRarity;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.ItemType;
import org.bukkit.inventory.meta.ItemMeta;
import org.jspecify.annotations.Nullable;

/** Item registry entry. */
@SuppressWarnings({"deprecation", "removal", "unchecked"})
final class MagnetiteItemType extends AbstractItemType implements ItemType.Typed<ItemMeta> {

    private final NamespacedKey key;
    private final Class<? extends ItemMeta> metaClass;

    MagnetiteItemType(NamespacedKey key) {
        this.key = key;
        Class<?> declared = ApiConstants.typeArgument(ItemType.class, KeyedProxy.enumName(key));
        this.metaClass = declared != null && ItemMeta.class.isAssignableFrom(declared)
                ? declared.asSubclass(ItemMeta.class) : ItemMeta.class;
    }

    @Override
    public NamespacedKey getKey() {
        return key;
    }

    @Override
    public boolean is(TypedKey<ItemType> type) {
        return RegistryElements.is(this, type);
    }

    @Override
    public boolean is(Key type) {
        return RegistryElements.is(this, type);
    }

    @Override
    public boolean is(TagKey<ItemType> type) {
        return RegistryElements.is(this, type);
    }

    @Override
    public String translationKey() {
        JsonElement known = data().get("translation_key");
        return known != null ? known.getAsString() : "item." + key.getNamespace() + "." + key.getKey();
    }

    @Override
    public String getTranslationKey() {
        return translationKey();
    }

    @Override
    public Typed<ItemMeta> typed() {
        return this;
    }

    @Override
    public <M extends ItemMeta> Typed<M> typed(Class<M> itemMetaType) {
        return (Typed<M>) (Typed<?>) this;
    }

    @Override
    public Class<ItemMeta> getItemMetaClass() {
        if (key.getKey().equals("air")) {
            throw new UnsupportedOperationException("Air does not have ItemMeta");
        }
        return (Class<ItemMeta>) metaClass;
    }

    @Override
    public ItemStack createItemStack() {
        return createItemStack(1);
    }

    @Override
    public ItemStack createItemStack(int amount) {
        return new MagnetiteItemStack(asMaterial(), amount);
    }

    @Override
    public ItemStack createItemStack(Consumer<? super ItemMeta> metaConfigurator) {
        return createItemStack(1, metaConfigurator);
    }

    @Override
    public ItemStack createItemStack(int amount, Consumer<? super ItemMeta> metaConfigurator) {
        ItemStack stack = createItemStack(amount);
        ItemMeta meta = stack.getItemMeta();
        metaConfigurator.accept(meta);
        stack.setItemMeta(meta);
        return stack;
    }

    @Override
    public Material asMaterial() {
        Material material = Material.getMaterial(KeyedProxy.enumName(key));
        if (material == null) {
            throw new IllegalStateException("No material for item " + key);
        }
        return material;
    }

    @Override
    public boolean hasBlockType() {
        return data().has("block");
    }

    private JsonObject data() {
        return EntryData.of("item", key);
    }

    @Override
    public BlockType getBlockType() {
        JsonElement block = data().get("block");
        if (block == null) {
            throw new IllegalStateException("The item type " + key + " has no corresponding block type");
        }
        return Registry.BLOCK.getOrThrow(Key.key(block.getAsString()));
    }

    @Override
    public int getMaxStackSize() {
        // Air has no stack of its own and counts as 64.
        int known = key.getKey().equals("air") ? 64 : GameData.get().maxStackSize(key);
        return known > 0 ? known : 64;
    }

    @Override
    public short getMaxDurability() {
        return (short) Math.max(0, GameData.get().maxDamage(key));
    }

    /** Default component facts of the item. */
    private record Facts(int nutrition, double saturation, boolean alwaysEdible, int burnTicks, String rarity,
            int compostChance) {
    }

    private volatile @Nullable Facts facts;

    private Facts facts() {
        Facts known = facts;
        if (known != null) {
            return known;
        }
        HostCall.Result r = HostCall.call(HostCall.ITEM,
                0, new Wire.Writer().i32(0).text(key.toString()).toBytes());
        if (!r.ok()) {
            return new Facts(-1, 0, false, 0, "common", -1);
        }
        Wire.Reader in = r.reader();
        known = new Facts(in.i32(), Double.longBitsToDouble(in.i64()), in.i32() != 0, in.i32(), in.text(), in.i32());
        facts = known;
        return known;
    }

    @Override
    public boolean isEdible() {
        // Food that cannot be eaten from the hand is not edible.
        return facts().nutrition() >= 0 && hasDefaultData(DataComponentTypes.CONSUMABLE);
    }

    @Override
    public boolean isFuel() {
        return facts().burnTicks() > 0;
    }

    @Override
    public int getBurnDuration() {
        return facts().burnTicks();
    }

    @Override
    public ItemRarity getItemRarity() {
        return ItemRarity.valueOf(facts().rarity().toUpperCase(Locale.ROOT));
    }

    @Override
    public boolean isCompostable() {
        return facts().compostChance() >= 0;
    }

    @Override
    public float getCompostChance() {
        int chance = facts().compostChance();
        if (chance < 0) {
            throw new IllegalArgumentException("The item type " + key + " is not compostable");
        }
        return chance / 100.0F;
    }

    @Override
    public @Nullable CreativeCategory getCreativeCategory() {
        // Creative tabs are no longer a property of items.
        return CreativeCategory.BUILDING_BLOCKS;
    }

    @Override
    public boolean isRecord() {
        return key.getKey().startsWith("music_disc_");
    }

    @Override
    public boolean isEnabledByFeature(World world) {
        return true;
    }

    @Override
    public @Nullable ItemType getCraftingRemainingItem() {
        JsonElement left = data().get("remainder");
        return left == null ? null : Registry.ITEM.getOrThrow(Key.key(left.getAsString()));
    }

    @Override
    public Multimap<Attribute, AttributeModifier> getDefaultAttributeModifiers() {
        return defaultModifiers(null);
    }

    @Override
    public Multimap<Attribute, AttributeModifier> getDefaultAttributeModifiers(EquipmentSlot slot) {
        return defaultModifiers(slot);
    }

    // The default attribute modifiers component.
    private Multimap<Attribute, AttributeModifier> defaultModifiers(@Nullable EquipmentSlot slot) {
        ItemAttributeModifiers modifiers = ItemDefaults
                .get(this, DataComponentTypes.ATTRIBUTE_MODIFIERS);
        if (modifiers == null) {
            return ImmutableMultimap.of();
        }
        ImmutableMultimap.Builder<Attribute, AttributeModifier> out = ImmutableMultimap.builder();
        for (ItemAttributeModifiers.Entry e : modifiers.modifiers()) {
            if (slot == null || e.getGroup().test(slot)) {
                out.put(e.attribute(), e.modifier());
            }
        }
        return out.build();
    }

    @Override
    public <T> @Nullable T getDefaultData(DataComponentType.Valued<T> type) {
        return ItemDefaults.get(this, type);
    }

    @Override
    public boolean hasDefaultData(DataComponentType type) {
        return ItemDefaults.has(this, type);
    }

    @Override
    public Set<DataComponentType> getDefaultDataTypes() {
        return ItemDefaults.types(this);
    }

    @Override
    public boolean equals(Object obj) {
        return obj == this;
    }

    @Override
    public int hashCode() {
        return key.hashCode();
    }

    @Override
    public String toString() {
        return "ItemType[" + key + "]";
    }
}
