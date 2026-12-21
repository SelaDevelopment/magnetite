package dev.magnetite.bridge.inventory;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.VanillaMode;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.persistence.MagnetitePersistentDataContainer;
import dev.magnetite.bridge.registry.GameData;
import dev.magnetite.bridge.vanilla.Items;
import dev.magnetite.bridge.world.LegacyData;
import io.papermc.paper.datacomponent.DataComponentType;
import io.papermc.paper.datacomponent.DataComponentTypes;
import io.papermc.paper.datacomponent.item.Repairable;
import io.papermc.paper.datacomponent.item.WrittenBookContent;
import io.papermc.paper.inventory.tooltip.TooltipContext;
import io.papermc.paper.persistence.PersistentDataContainerView;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.TypedKey;
import java.io.ByteArrayOutputStream;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashSet;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.function.Consumer;
import java.util.function.Predicate;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.format.TextColor;
import net.kyori.adventure.text.format.TextDecoration;
import org.bukkit.Bukkit;
import org.bukkit.Material;
import org.bukkit.configuration.serialization.DelegateDeserialization;
import org.bukkit.enchantments.Enchantment;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Player;
import org.bukkit.inventory.ItemRarity;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.ItemType;
import org.bukkit.inventory.meta.Damageable;
import org.bukkit.inventory.meta.ItemMeta;
import org.bukkit.material.MaterialData;
import org.bukkit.persistence.PersistentDataContainer;
import org.jspecify.annotations.Nullable;

/** The item stack behind every paper-api ItemStack. */
@SuppressWarnings({"deprecation", "removal"})
@DelegateDeserialization(ItemStack.class)
public final class MagnetiteItemStack extends ItemStack {

    private static final byte[] NO_COMPONENTS = {0, 0};

    private Material type;
    private int amount;
    private @Nullable ItemMeta meta;
    // True when the meta changed since Rust last saw it.
    private boolean dirty;
    // Codec bytes after the count. Valid while the type is wireType.
    private byte @Nullable [] wire;
    private int wireIdLength;
    private @Nullable Material wireType;
    // Components read for the codec bytes below.
    private ComponentStore.@Nullable Snapshot snapshot;
    private byte @Nullable [] snapshotWire;
    private @Nullable Material snapshotType;
    // The legacy data a plugin gave the stack.
    private @Nullable MaterialData data;
    // Hears of every change of a stack that shows a slot.
    private @Nullable Runnable keeper;

    /** Creates a stack. */
    public MagnetiteItemStack(Material type, int amount) {
        this.type = Objects.requireNonNull(type, "type");
        this.amount = type.isAir() ? 0 : amount;
    }

    /** Keeps the codec bytes Rust sent for this stack. */
    void wire(byte[] tail, int idLength) {
        wire = tail;
        wireIdLength = idLength;
        wireType = type;
    }

    /** Makes someone hear of every change of this stack. */
    public void keptBy(Runnable keeper) {
        this.keeper = keeper;
    }

    private void changed() {
        Runnable hears = keeper;
        if (hears != null) {
            hears.run();
        }
    }

    /** Takes over the whole state of another stack. */
    public void adopt(MagnetiteItemStack other) {
        type = other.type;
        amount = other.amount;
        meta = other.meta == null ? null : other.meta.clone();
        dirty = other.dirty;
        wire = other.wire;
        wireIdLength = other.wireIdLength;
        wireType = other.wireType;
        snapshot = null;
        changed();
    }

    /** Returns the codec bytes after the count while the stack is unchanged. */
    byte @Nullable [] wireTail() {
        byte[] tail = wire;
        return tail != null && type == wireType ? tail : null;
    }

    // Component bytes after the item id.
    private byte[] components() {
        byte[] tail = wireTail();
        return tail == null ? NO_COMPONENTS : Arrays.copyOfRange(tail, wireIdLength, tail.length);
    }

    // Meta

    @Override
    public @Nullable ItemMeta getItemMeta() {
        if (isEmpty()) {
            return null;
        }
        // Components that only repeat the defaults of the item go away.
        settle();
        return ItemMetaHandler.copy(meta());
    }

    @Override
    public boolean hasItemMeta() {
        if (isEmpty()) {
            return false;
        }
        settle();
        if (!metaDirty() && wireTail() != null) {
            return components().length > NO_COMPONENTS.length;
        }
        ItemMetaHandler handler = ItemMetaHandler.of(meta());
        return handler == null || !handler.isEmpty();
    }

    @Override
    public boolean setItemMeta(@Nullable ItemMeta itemMeta) {
        if (isEmpty()) {
            return false;
        }
        if (itemMeta == null) {
            clearData();
            changed();
            return true;
        }
        if (!MagnetiteItemFactory.INSTANCE.isApplicable(itemMeta, type)) {
            return false;
        }
        meta = ItemMetaHandler.copyFor(itemMeta, type);
        dirty = true;
        changed();
        return true;
    }

    // Forgets every component.
    private void clearData() {
        meta = null;
        dirty = false;
        wire = null;
        snapshot = null;
    }

    // The meta.
    private ItemMeta meta() {
        ItemMeta current = meta;
        if (current == null) {
            byte[] tail = wireTail();
            if (tail != null && tail.length > wireIdLength + 2 && HostCall.available()) {
                HostCall.Result r = HostCall.call(
                        HostCall.ITEM_META_GET, 0,
                        new Wire.Writer().bytes(fullBytes(tail)).toBytes());
                if (r.ok()) {
                    current = ItemMetaHandler.fromRecord(type, r.reader());
                }
            }
            if (current == null) {
                current = ItemMetaHandler.create(type);
            }
            meta = current;
        }
        return current;
    }

    // Count then tail.
    private byte[] fullBytes(byte[] tail) {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        int rest = amount;
        while ((rest & ~0x7F) != 0) {
            out.write((rest & 0x7F) | 0x80);
            rest >>>= 7;
        }
        out.write(rest);
        out.write(tail, 0, tail.length);
        return out.toByteArray();
    }

    /** Tells whether the meta changed since Rust last saw it. */
    boolean metaDirty() {
        return dirty && meta != null;
    }

    /** Encodes the stack with its changed meta. */
    byte @Nullable [] encodeWithMeta(byte[] plain) {
        ItemMetaHandler handler = ItemMetaHandler.of(meta);
        if (handler == null || !HostCall.available()) {
            return null;
        }
        byte[] tail = wireTail();
        byte[] base = tail != null ? fullBytes(tail) : plain;
        byte[] input = new Wire.Writer().bytes(base).raw(handler.toRecord()).toBytes();
        HostCall.Result r = HostCall.call(
                HostCall.ITEM_META_SET, 0, input);
        if (!r.ok()) {
            return null;
        }
        byte[] out = r.reader().bytes();
        MagnetiteItemStack decoded = ItemCodec.decode(out);
        if (decoded != null && decoded.wire != null) {
            wire = decoded.wire;
            wireIdLength = decoded.wireIdLength;
            wireType = type;
            meta = null;
            dirty = false;
        }
        return out;
    }

    // Type and amount

    @Override
    public Material getType() {
        return amount <= 0 ? Material.AIR : type;
    }

    @Override
    public void setType(Material given) {
        Preconditions.checkArgument(given != null, "Material cannot be null");
        Material next = itemOf(given);
        if (next == type) {
            return;
        }
        if (type.isAir() || next.isAir()) {
            type = next;
            amount = next.isAir() ? 0 : 1;
            clearData();
            changed();
            return;
        }
        // Components that only the old item shows stay behind.
        ItemMeta old = hasItemMeta() ? meta() : null;
        type = next;
        clearData();
        if (old != null) {
            meta = ItemMetaHandler.copyFor(old, next);
            dirty = true;
        }
        changed();
    }

    // The item of a material. Blocks without an item have none.
    private static Material itemOf(Material material) {
        Material modern = material.isLegacy()
                ? Bukkit.getUnsafe().fromLegacy(new MaterialData(material), true) : material;
        return modern.isItem() ? modern : Material.AIR;
    }

    @Override
    public ItemStack withType(Material given) {
        Preconditions.checkArgument(given != null, "Material cannot be null");
        MagnetiteItemStack copy = (MagnetiteItemStack) clone();
        Material next = itemOf(given);
        int id = next.isAir() ? -1 : GameData.get().itemId(next);
        copy.settle();
        if (id < 0 || copy.isEmpty()) {
            copy.setType(next);
            return copy;
        }
        // Every component moves to the new item.
        byte[] components = copy.components();
        ByteArrayOutputStream tail = new ByteArrayOutputStream();
        ItemCodec.writeVarInt(tail, id);
        int idLength = tail.size();
        tail.write(components, 0, components.length);
        copy.type = next;
        copy.clearData();
        copy.wire(tail.toByteArray(), idLength);
        return copy;
    }

    @Override
    public int getAmount() {
        return amount;
    }

    @Override
    public void setAmount(int amount) {
        if (!type.isAir()) {
            this.amount = amount;
            changed();
        }
    }

    @Override
    public int getMaxStackSize() {
        // A stack with its own components may change its size.
        if ((wireTail() != null || metaDirty()) && ComponentStore.available()
                && components0().shown().get("minecraft:max_stack_size") instanceof Number size) {
            return size.intValue();
        }
        ItemType itemType = type.isLegacy() ? null : type.asItemType();
        return itemType == null ? 64 : itemType.getMaxStackSize();
    }

    @Override
    public boolean isEmpty() {
        return type.isAir() || amount <= 0;
    }

    // The damage that breaks the item.
    private int maxDamage() {
        return ComponentStore.available() && components0().shown().get("minecraft:max_damage") instanceof Number most
                ? most.intValue() : type.getMaxDurability();
    }

    @Override
    public short getDurability() {
        if (isEmpty()) {
            return (short) (type.isAir() ? -1 : 0);
        }
        return meta() instanceof Damageable worn ? (short) Math.clamp(worn.getDamage(), 0, maxDamage()) : 0;
    }

    @Override
    public void setDurability(short durability) {
        if (!isEmpty()) {
            int damage = Math.clamp(durability, 0, maxDamage());
            if (meta() instanceof Damageable worn) {
                worn.setDamage(damage);
                dirty = true;
                changed();
            }
        }
    }

    @Override
    public MaterialData getData() {
        MaterialData given = data;
        return given != null ? given : LegacyData.itemData(getType());
    }

    @Override
    public void setData(@Nullable MaterialData data) {
        this.data = data;
    }

    // Enchantments

    @Override
    public boolean containsEnchantment(Enchantment ench) {
        return meta().hasEnchant(ench);
    }

    @Override
    public int getEnchantmentLevel(Enchantment ench) {
        return meta().getEnchantLevel(ench);
    }

    @Override
    public Map<Enchantment, Integer> getEnchantments() {
        return meta().getEnchants();
    }

    @Override
    public void addUnsafeEnchantment(Enchantment ench, int level) {
        if (!isEmpty()) {
            meta().addEnchant(ench, level, true);
            dirty = true;
            changed();
        }
    }

    @Override
    public int removeEnchantment(Enchantment ench) {
        int level = meta().getEnchantLevel(ench);
        if (level != 0) {
            meta().removeEnchant(ench);
            dirty = true;
            changed();
        }
        return level;
    }

    @Override
    public void removeEnchantments() {
        meta().removeEnchantments();
        dirty = true;
        changed();
    }

    // Persistent data

    @Override
    public PersistentDataContainerView getPersistentDataContainer() {
        ItemMetaHandler handler = ItemMetaHandler.of(meta());
        return handler != null ? handler.persistentData().copy() : new MagnetitePersistentDataContainer();
    }

    @Override
    public boolean editPersistentDataContainer(Consumer<PersistentDataContainer> consumer) {
        ItemMetaHandler handler = isEmpty() ? null : ItemMetaHandler.of(meta());
        if (handler == null) {
            return false;
        }
        consumer.accept(handler.persistentData());
        dirty = true;
        changed();
        return true;
    }

    // Comparison

    @Override
    public boolean isSimilar(@Nullable ItemStack stack) {
        if (stack == null) {
            return false;
        }
        if (stack == this) {
            return true;
        }
        if (stack.getType() != getType()) {
            return false;
        }
        ItemStack raw = ItemCodec.unwrap(stack);
        if (raw instanceof MagnetiteItemStack other && ComponentStore.available()) {
            // Encoding settles changed meta.
            settle();
            other.settle();
            return Arrays.equals(components(), other.components()) || matchesWithoutData(other, Set.of(), true);
        }
        // Without Rust the components stay unread bytes that must match.
        byte[] theirs = raw instanceof MagnetiteItemStack other ? other.components() : NO_COMPONENTS;
        if (!Arrays.equals(components(), theirs)) {
            return false;
        }
        boolean mine = hasItemMeta();
        if (mine != raw.hasItemMeta()) {
            return false;
        }
        return !mine || Objects.equals(meta(), raw.getItemMeta());
    }

    // Writes changed meta into the codec bytes.
    private void settle() {
        if (metaDirty() && !isEmpty()) {
            ItemCodec.encode(this);
        }
    }

    @Override
    public boolean equals(@Nullable Object obj) {
        return obj instanceof ItemStack stack && stack.getAmount() == amount && isSimilar(stack);
    }

    @Override
    public int hashCode() {
        if (!ComponentStore.available()) {
            return Objects.hash(getType(), amount, hasItemMeta() ? meta() : null);
        }
        settle();
        int data = 0;
        if (!isEmpty() && components().length > NO_COMPONENTS.length) {
            ComponentStore.Snapshot held = components0();
            for (String name : held.patched()) {
                data += name.hashCode() ^ Nbt.hash(held.shown().get(name));
            }
            data += held.removed().hashCode();
        }
        return Objects.hash(getType(), amount, data);
    }

    @Override
    public ItemStack clone() {
        MagnetiteItemStack copy = new MagnetiteItemStack(type, amount);
        ItemMeta current = meta;
        copy.meta = current == null ? null : ItemMetaHandler.copy(current);
        copy.wire = wire;
        copy.wireIdLength = wireIdLength;
        copy.wireType = wireType;
        copy.dirty = dirty;
        copy.data = data == null ? null : data.clone();
        copy.snapshot = snapshot;
        copy.snapshotWire = snapshotWire;
        copy.snapshotType = snapshotType;
        return copy;
    }

    // Names

    @Override
    public String translationKey() {
        ItemType item = Objects.requireNonNull(getType().asItemType(), "an item");
        return item.translationKey();
    }

    @Override
    public Component effectiveName() {
        if (isEmpty()) {
            return Component.empty();
        }
        return styledName().color(nameColor());
    }

    /** Returns the name with slanted letters when it is a custom one. */
    Component styledName() {
        Component name = Component.empty().append(plainName());
        return customName() == null ? name : name.decorate(TextDecoration.ITALIC);
    }

    private @Nullable Component customName() {
        return isEmpty() || !ComponentStore.available() ? null : getData(DataComponentTypes.CUSTOM_NAME);
    }

    /** Returns the color of the name. Enchantments make an item rarer. */
    TextColor nameColor() {
        ItemRarity rarity = ComponentStore.available() ? getData(DataComponentTypes.RARITY) : null;
        if (rarity == null) {
            rarity = ItemRarity.COMMON;
        }
        if (!meta().hasEnchants()) {
            return rarity.color();
        }
        return (rarity == ItemRarity.RARE || rarity == ItemRarity.EPIC ? ItemRarity.EPIC : ItemRarity.RARE).color();
    }

    private Component plainName() {
        if (isEmpty() || !ComponentStore.available()) {
            return Component.translatable(translationKey());
        }
        Component custom = customName();
        if (custom != null) {
            return custom;
        }
        WrittenBookContent book = getData(DataComponentTypes.WRITTEN_BOOK_CONTENT);
        if (book != null && !book.title().raw().isBlank()) {
            return Component.text(book.title().raw());
        }
        return itemName();
    }

    /** Returns the name of the item without its custom name. */
    Component itemName() {
        if (isEmpty() || !ComponentStore.available()) {
            return Component.translatable(translationKey());
        }
        Component held = ItemNames.of(type.getKey().getKey(), translationKey(), components0().shown());
        if (held != null) {
            return held;
        }
        Component name = getData(DataComponentTypes.ITEM_NAME);
        return name == null ? Component.translatable(translationKey()) : name;
    }

    @Override
    public Map<String, Object> serialize() {
        return ItemOps.toSaved(this);
    }

    // Data components.

    // The components of this stack.
    private ComponentStore.Snapshot components0() {
        if (isEmpty()) {
            return ComponentStore.Snapshot.EMPTY;
        }
        ComponentStore.Snapshot known = snapshot;
        if (known != null && snapshotWire == wire && snapshotType == type && !metaDirty()) {
            return known;
        }
        known = ComponentStore.read(ItemCodec.encode(this));
        snapshot = known;
        snapshotWire = wire;
        snapshotType = type;
        return known;
    }

    private static String nameOf(DataComponentType type) {
        return type.getKey().toString();
    }

    @SuppressWarnings("unchecked")
    private static <T> ComponentType.WithValue<T> valued(DataComponentType.Valued<T> type) {
        ComponentType known = ComponentRegistry.get().byName(nameOf(type));
        if (known instanceof ComponentType.WithValue<?> v) {
            return (ComponentType.WithValue<T>) v;
        }
        throw new IllegalArgumentException("Unknown data component type " + type);
    }

    // Applies changes through Rust and takes over the changed item.
    private void patch(List<ComponentStore.Change> changes) {
        if (isEmpty() || changes.isEmpty()) {
            return;
        }
        byte[] bytes = ComponentStore.patch(ItemCodec.encode(this), changes);
        MagnetiteItemStack decoded = ItemCodec.decode(bytes);
        if (decoded == null || decoded.wire == null) {
            return;
        }
        wire = decoded.wire;
        wireIdLength = decoded.wireIdLength;
        wireType = type;
        meta = null;
        dirty = false;
        snapshot = null;
        changed();
    }

    private void patch(int kind, DataComponentType type, @Nullable Object nbt) {
        patch(List.of(new ComponentStore.Change(kind, nameOf(type), nbt)));
    }

    @Override
    public <T> @Nullable T getData(DataComponentType.Valued<T> type) {
        ComponentType.WithValue<T> valued = valued(type);
        Object nbt = components0().shown().get(valued.name());
        return nbt == null ? null : valued.read(nbt);
    }

    @Override
    public <T> void setData(DataComponentType.Valued<T> type, T value) {
        Preconditions.checkArgument(value != null, "value cannot be null");
        if (isEmpty()) {
            return;
        }
        ComponentType.WithValue<T> valued = valued(type);
        patch(ComponentStore.SET, type, valued.write(value));
    }

    @Override
    public void setData(DataComponentType.NonValued type) {
        if (!isEmpty()) {
            patch(ComponentStore.SET, type, Nbt.compound());
        }
    }

    @Override
    public boolean hasData(DataComponentType type) {
        return components0().shown().containsKey(nameOf(type));
    }

    @Override
    public Set<DataComponentType> getDataTypes() {
        Set<DataComponentType> out = new LinkedHashSet<>();
        for (String name : components0().shown().keySet()) {
            ComponentType t = ComponentRegistry.get().byName(name);
            if (t != null) {
                out.add(t);
            }
        }
        return Collections.unmodifiableSet(out);
    }

    @Override
    public void unsetData(DataComponentType type) {
        patch(ComponentStore.UNSET, type, null);
    }

    @Override
    public void resetData(DataComponentType type) {
        patch(ComponentStore.RESET, type, null);
    }

    @Override
    public boolean isDataOverridden(DataComponentType type) {
        return components0().overridden(nameOf(type));
    }

    // The components of any stack.
    private static ComponentStore.Snapshot componentsOf(ItemStack stack) {
        if (stack instanceof MagnetiteItemStack m) {
            return m.components0();
        }
        return stack.isEmpty() ? ComponentStore.Snapshot.EMPTY : ComponentStore.read(ItemCodec.encode(stack));
    }

    @Override
    public void copyDataFrom(ItemStack source, Predicate<DataComponentType> filter) {
        // Set entries set and removed ones removed.
        ComponentStore.Snapshot from = componentsOf(source);
        List<ComponentStore.Change> changes = new ArrayList<>();
        for (String name : from.patched()) {
            ComponentType t = ComponentRegistry.get().byName(name);
            if (t != null && filter.test(t)) {
                changes.add(new ComponentStore.Change(ComponentStore.SET, name, from.shown().get(name)));
            }
        }
        for (String name : from.removed()) {
            ComponentType t = ComponentRegistry.get().byName(name);
            if (t != null && filter.test(t)) {
                changes.add(new ComponentStore.Change(ComponentStore.UNSET, name, null));
            }
        }
        patch(changes);
    }

    @Override
    public boolean matchesWithoutData(ItemStack item, Set<DataComponentType> exclude, boolean ignoreCount) {
        if (item == this) {
            return true;
        }
        if (!ignoreCount && item.getAmount() != amount) {
            return false;
        }
        if (item.getType() != type) {
            return false;
        }
        // The item types match.
        Set<String> skip = new HashSet<>();
        exclude.forEach(t -> skip.add(nameOf(t)));
        ComponentStore.Snapshot mine = components0();
        ComponentStore.Snapshot theirs = componentsOf(item);
        Set<String> names = new HashSet<>(mine.patched());
        names.addAll(mine.removed());
        names.addAll(theirs.patched());
        names.addAll(theirs.removed());
        for (String name : names) {
            if (skip.contains(name)) {
                continue;
            }
            if (mine.removed().contains(name) != theirs.removed().contains(name)) {
                return false;
            }
            Object a = mine.patched().contains(name) ? mine.shown().get(name) : null;
            Object b = theirs.patched().contains(name) ? theirs.shown().get(name) : null;
            if (!Nbt.same(a, b)) {
                return false;
            }
        }
        return true;
    }

    @Override
    public boolean isRepairableBy(ItemStack repairMaterial) {
        // The repairable component lists the repair items.
        Repairable repairable =
                getData(DataComponentTypes.REPAIRABLE);
        if (repairable == null || repairMaterial.isEmpty()) {
            return false;
        }
        Key key = Key.key(repairMaterial.getType().getKey().toString());
        return repairable.types().contains(TypedKey.create(
                RegistryKey.ITEM, key));
    }

    @Override
    public int getMaxItemUseDuration(LivingEntity entity) {
        return isEmpty() ? 0 : ItemOps.useTicks(this);
    }

    @Override
    public List<Component> computeTooltipLines(TooltipContext tooltipContext, @Nullable Player player) {
        if (!VanillaMode.ready()) {
            throw new UnsupportedOperationException(VanillaMode.ABSENT);
        }
        return Items.tooltip(this, tooltipContext);
    }

    @Override
    public byte[] serializeAsBytes() {
        return ItemOps.toBytes(this);
    }
}
