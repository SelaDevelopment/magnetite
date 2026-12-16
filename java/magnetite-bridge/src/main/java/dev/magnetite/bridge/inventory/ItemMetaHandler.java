package dev.magnetite.bridge.inventory;

import com.google.common.base.Preconditions;
import com.google.common.collect.Multimap;
import dev.magnetite.bridge.Forwarding;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.nbt.Snbt;
import dev.magnetite.bridge.persistence.MagnetitePersistentDataContainer;
import dev.magnetite.bridge.registry.Unimplemented;
import dev.magnetite.bridge.server.Text;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.stream.Collectors;
import net.kyori.adventure.text.Component;
import net.md_5.bungee.api.chat.BaseComponent;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.attribute.Attribute;
import org.bukkit.attribute.AttributeModifier;
import org.bukkit.block.BlockState;
import org.bukkit.enchantments.Enchantment;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemFlag;
import org.bukkit.inventory.meta.ItemMeta;
import org.jspecify.annotations.Nullable;

/** The data behind an item meta. Not thread safe. */
@SuppressWarnings({"deprecation", "removal"})
public final class ItemMetaHandler implements InvocationHandler {

    private static final String REMOVED = "!minecraft:";
    private static final String SCALES = "map_post_processing";
    private static final Object[] NO_ARGS = {};

    private final MetaKind kind;
    // The block whose state the item holds.
    private final @Nullable Material block;
    private @Nullable Component customName;
    private @Nullable Component itemName;
    private @Nullable List<Component> lore;
    private final Map<Enchantment, Integer> enchants = MetaKinds.sorted();
    private boolean unbreakable;
    private @Nullable Integer damage;
    private int repairCost;
    // Only the meta knows whether a map scales.
    private boolean scaling;
    private final MetaAttributes attributes = new MetaAttributes();
    private final MagnetitePersistentDataContainer pdc;
    // The other components as NBT.
    private final Map<String, Object> raw = new LinkedHashMap<>();

    private ItemMetaHandler(MetaKind kind, @Nullable Material block, MagnetitePersistentDataContainer pdc) {
        this.kind = kind;
        this.block = block;
        this.pdc = pdc;
    }

    private static ItemMetaHandler empty(MetaKind kind, @Nullable Material material) {
        return new ItemMetaHandler(kind, kind == MetaKind.TILE_ENTITY ? material : null,
                new MagnetitePersistentDataContainer());
    }

    /** Creates an empty meta for an item. */
    public static ItemMeta create(@Nullable Material material) {
        return create(MetaKind.of(material), material);
    }

    /** Creates an empty meta of a kind. */
    static ItemMeta create(MetaKind kind, @Nullable Material material) {
        return kind.make(empty(kind, material));
    }

    /** Returns the handler behind a meta made here. */
    public static @Nullable ItemMetaHandler of(@Nullable ItemMeta meta) {
        return meta instanceof Forwarding forwarding && forwarding.backing() instanceof ItemMetaHandler handler
                ? handler : null;
    }

    /** Copies a meta. */
    public static ItemMeta copy(ItemMeta meta) {
        ItemMetaHandler source = of(meta);
        return source == null ? meta.clone() : source.kind.make(source.copyTo(source.kind, source.block));
    }

    /** Copies a meta for another item. */
    static ItemMeta copyFor(ItemMeta meta, Material material) {
        ItemMetaHandler source = of(meta);
        if (source == null) {
            return meta.clone();
        }
        MetaKind target = MetaKind.of(material);
        return target.make(source.copyTo(target, target == MetaKind.TILE_ENTITY ? material : null));
    }

    private ItemMetaHandler copyTo(MetaKind target, @Nullable Material of) {
        ItemMetaHandler copy = new ItemMetaHandler(target, of, pdc.copy());
        copy.customName = customName;
        copy.itemName = itemName;
        copy.lore = lore == null ? null : new ArrayList<>(lore);
        copy.enchants.putAll(enchants);
        copy.unbreakable = unbreakable;
        copy.damage = damage;
        copy.repairCost = repairCost;
        copy.scaling = scaling && target == MetaKind.MAP;
        copy.attributes.copy(attributes);
        copy.raw.putAll(copyCompound(raw));
        if (target != kind) {
            // Components only this kind shows stay behind.
            for (String component : kind.components()) {
                if (!target.components().contains(component)) {
                    copy.raw.remove(component);
                }
            }
        }
        return copy;
    }

    /** Returns the kind of the meta. */
    MetaKind kind() {
        return kind;
    }

    /** Returns the block whose state the item holds. */
    @Nullable Material block() {
        return block;
    }

    /** Returns the components kept as NBT. */
    Map<String, Object> raw() {
        return raw;
    }

    /** Returns the attribute modifiers. */
    MetaAttributes attributes() {
        return attributes;
    }

    /** Returns the custom name. */
    @Nullable Component customName() {
        return customName;
    }

    /** Sets the custom name. */
    void customName(@Nullable Component name) {
        customName = name;
    }

    /** Returns the name of the item. */
    @Nullable Component itemName() {
        return itemName;
    }

    /** Returns the lore. */
    List<Component> lore() {
        return lore == null ? List.of() : lore;
    }

    /** Returns the enchantments. */
    Map<Enchantment, Integer> enchants() {
        return enchants;
    }

    /** Returns the repair cost. */
    int repairCost() {
        return repairCost;
    }

    /** Returns the damage. */
    @Nullable Integer damage() {
        return damage;
    }

    /** Tells whether the map scales. */
    boolean scaling() {
        return scaling;
    }

    /** Tells whether the item never breaks. */
    boolean unbreakable() {
        return unbreakable;
    }

    /** Tells whether nothing is set. */
    public boolean isEmpty() {
        return customName == null && itemName == null && lore == null && enchants.isEmpty() && !unbreakable
                && damage == null && repairCost <= 0 && !scaling && !attributes.set() && pdc.isEmpty() && raw.isEmpty();
    }

    /** Returns the live persistent data container of the item. */
    public MagnetitePersistentDataContainer persistentData() {
        return pdc;
    }

    // The record that crosses to Rust.

    private static String json(@Nullable Component text) {
        return text == null ? "" : Text.toJson(text);
    }

    // The NBT components with plugin data and attributes.
    private Map<String, Object> merged() {
        Map<String, Object> out = new LinkedHashMap<>(raw);
        if (!pdc.isEmpty()) {
            Map<String, Object> data = copyCompound(ComponentAdapters.map(out.get("custom_data")));
            data.put(SavedMeta.PLUGIN_DATA, pdc.toNbt());
            out.put("custom_data", data);
        }
        if (attributes.set()) {
            out.put("attribute_modifiers", attributes.toNbt());
        }
        return out;
    }

    /** Writes the meta record Rust applies to an item. */
    public byte[] toRecord() {
        Wire.Writer w = new Wire.Writer();
        w.text(json(customName)).text(json(itemName));
        w.i32(lore().size());
        lore().forEach(line -> w.text(json(line)));
        w.i32(enchants.size());
        enchants.forEach((enchantment, level) -> w.text(enchantment.getKey().toString()).i32(level));
        w.i32(unbreakable ? 1 : 0);
        w.i32(damage == null ? -1 : damage);
        w.i32(repairCost > 0 ? repairCost : -1);
        Map<String, Object> out = merged();
        // An item keeps no empty list of modifiers.
        if (attributes.all().isEmpty()) {
            out.remove("attribute_modifiers");
        }
        if (scaling) {
            out.put(SCALES, 1);
        }
        w.i32(out.size());
        out.forEach((key, value) -> w.text(key).bytes(Nbt.encode(value)));
        return w.toBytes();
    }

    /** Reads a meta record from Rust. */
    public static ItemMeta fromRecord(@Nullable Material material, Wire.Reader in) {
        return fromRecord(MetaKind.of(material), material, in);
    }

    /** Reads a meta record from Rust into a kind. */
    static ItemMeta fromRecord(MetaKind kind, @Nullable Material material, Wire.Reader in) {
        ItemMetaHandler h = empty(kind, material);
        String name = in.text();
        h.customName = name.isEmpty() ? null : Text.fromJson(name);
        String itemName = in.text();
        h.itemName = itemName.isEmpty() ? null : Text.fromJson(itemName);
        int lines = in.i32();
        if (lines > 0) {
            List<Component> lore = new ArrayList<>(lines);
            for (int i = 0; i < lines; i++) {
                lore.add(Text.fromJson(in.text()));
            }
            h.lore = lore;
        }
        for (int count = in.i32(); count > 0; count--) {
            NamespacedKey key = NamespacedKey.fromString(in.text());
            int level = in.i32();
            Enchantment enchantment = key == null ? null : Registry.ENCHANTMENT.get(key);
            if (enchantment != null) {
                h.enchants.put(enchantment, level);
            }
        }
        h.unbreakable = in.i32() != 0;
        int damage = in.i32();
        h.damage = damage < 0 ? null : damage;
        h.repairCost = Math.max(in.i32(), 0);
        if (in.hasMore()) {
            for (int count = in.i32(); count > 0; count--) {
                String key = in.text();
                h.put(key, Nbt.decode(in.bytes()));
            }
        }
        return kind.make(h);
    }

    /** Takes over one saved component. */
    void put(String component, Object value) {
        if (component.equals(SCALES)) {
            scaling = Integer.valueOf(1).equals(value);
            return;
        }
        if (component.equals("custom_data") && value instanceof Map<?, ?> data) {
            Map<String, Object> rest = copyCompound(data);
            if (rest.remove(SavedMeta.PLUGIN_DATA) instanceof Map<?, ?> values) {
                pdc.copyFrom(MagnetitePersistentDataContainer.fromNbt(copyCompound(values)));
            }
            if (!rest.isEmpty()) {
                raw.put(component, rest);
            }
        } else if (component.equals("attribute_modifiers") && value instanceof List<?> list) {
            attributes.fromNbt(list);
        } else {
            raw.put(component, value);
        }
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> copyCompound(Map<?, ?> source) {
        return (Map<String, Object>) Nbt.decode(Nbt.encode(source));
    }

    // Comparison and text forms.

    private boolean sameData(ItemMetaHandler other) {
        return Objects.equals(customName, other.customName) && Objects.equals(itemName, other.itemName)
                && lore().equals(other.lore()) && enchants.equals(other.enchants) && unbreakable == other.unbreakable
                && Objects.equals(damage, other.damage) && Math.max(repairCost, 0) == Math.max(other.repairCost, 0)
                && scaling == other.scaling && attributes.equals(other.attributes) && pdc.equals(other.pdc)
                && Nbt.same(compared(), other.compared());
    }

    // The order of hidden components does not matter.
    private Map<String, Object> compared() {
        Map<String, Object> display = ComponentAdapters.map(raw.get("tooltip_display"));
        if (!(display.get("hidden_components") instanceof List<?> hidden)) {
            return raw;
        }
        Map<String, Object> shown = new LinkedHashMap<>(display);
        shown.put("hidden_components", hidden.stream().map(String::valueOf).sorted().toList());
        Map<String, Object> out = new LinkedHashMap<>(raw);
        out.put("tooltip_display", shown);
        return out;
    }

    private int dataHash() {
        return Objects.hash(customName, itemName, lore(), enchants, unbreakable, damage, Math.max(repairCost, 0),
                attributes, pdc.getSize(), Nbt.hash(compared()));
    }

    // Every component under its full name in the order of the fields.
    private Map<String, Object> components() {
        Map<String, Object> out = new LinkedHashMap<>();
        if (customName != null) {
            out.put("custom_name", MetaComponents.componentToNbt(customName));
        }
        if (itemName != null) {
            out.put("item_name", MetaComponents.componentToNbt(itemName));
        }
        if (lore != null) {
            out.put("lore", lore.stream().map(MetaComponents::componentToNbt).toList());
        }
        if (!enchants.isEmpty()) {
            out.put("enchantments", MetaKinds.enchantmentNbt(enchants));
        }
        if (repairCost > 0) {
            out.put("repair_cost", repairCost);
        }
        if (unbreakable) {
            out.put("unbreakable", Nbt.compound());
        }
        if (damage != null) {
            out.put("damage", damage);
        }
        out.putAll(merged());
        Map<String, Object> full = new LinkedHashMap<>();
        out.forEach((name, value) -> full.put(name.contains(":") ? name : "minecraft:" + name, value));
        return full;
    }

    private String componentString() {
        return components().entrySet().stream()
                .map(e -> e.getKey().startsWith("!") ? e.getKey() : e.getKey() + "=" + Snbt.spaced(e.getValue()))
                .collect(Collectors.joining(",", "[", "]"));
    }

    // Calls.

    @Override
    public @Nullable Object invoke(Object self, Method method, Object @Nullable [] args) {
        Object[] a = args == null ? NO_ARGS : args;
        String name = method.getName();
        Object out = common(self, name, a);
        if (out == MetaComponents.UNHANDLED) {
            out = names(name, a);
        }
        if (out == MetaComponents.UNHANDLED) {
            out = settings(name, a);
        }
        if (out == MetaComponents.UNHANDLED && name.contains("BlockState")) {
            out = blockState(name, a);
        }
        if (out == MetaComponents.UNHANDLED) {
            out = MetaComponents.handle(self, raw, kind, name, a);
        }
        if (out == MetaComponents.UNHANDLED) {
            out = MetaProperties.handle(raw, name, a);
        }
        if (out == MetaComponents.UNHANDLED) {
            throw Unimplemented.of(kind.shape().getSimpleName() + "." + name);
        }
        // A set component is no longer a removed one.
        raw.keySet().removeIf(key -> key.startsWith(REMOVED) && raw.containsKey(key.substring(REMOVED.length())));
        return out;
    }

    private @Nullable Object common(Object self, String name, Object[] a) {
        return switch (name) {
            case "equals" -> {
                ItemMetaHandler other = a[0] instanceof ItemMeta meta ? of(meta) : null;
                yield other != null && (other == this || sameData(other));
            }
            case "hashCode" -> dataHash();
            case "toString" -> kind.name() + "_META:" + SavedMeta.write(this);
            case "clone" -> kind.make(copyTo(kind, block));
            case "serialize" -> Collections.unmodifiableMap(SavedMeta.write(this));
            case "getAsString" -> Snbt.compact(components());
            case "getAsComponentString" -> componentString();
            case "getPersistentDataContainer" -> pdc;
            case "getCustomTagContainer" -> new OldTagContainer(pdc);
            case "setVersion" -> null;
            case "getBlockData" -> MetaBlocks.data((Material) a[0], raw.get("block_state"));
            case "hasBlockData" -> raw.containsKey("block_state");
            case "isScaling" -> scaling;
            case "setScaling" -> {
                scaling = (Boolean) a[0];
                yield null;
            }
            case "setBlockData" -> {
                MetaComponents.put(raw, "block_state", a[0] == null ? null : MetaBlocks.saved(a[0]));
                yield null;
            }
            default -> MetaComponents.UNHANDLED;
        };
    }

    // The custom name with its older names then the item name and the lore.
    private @Nullable Object names(String name, Object[] a) {
        switch (name) {
            case "hasCustomName" -> {
                return customName != null;
            }
            case "customName" -> {
                if (a.length == 0) {
                    return customName;
                }
                customName = (Component) a[0];
            }
            case "getDisplayName" -> {
                return MetaText.legacy(customName);
            }
            case "getDisplayNameComponent" -> {
                return MetaText.bungee(customName);
            }
            case "setDisplayName" -> customName = a[0] == null || a[0].equals("") ? null
                    : MetaText.parse((String) a[0]);
            case "setDisplayNameComponent" -> customName = a[0] == null ? null
                    : MetaText.adventure((BaseComponent[]) a[0]);
            case "hasItemName" -> {
                return itemName != null;
            }
            case "itemName" -> {
                if (a.length == 0) {
                    return itemName == null ? Component.empty() : itemName;
                }
                itemName = (Component) a[0];
            }
            case "getItemName" -> {
                return MetaText.legacy(itemName);
            }
            case "setItemName" -> itemName = a[0] == null ? null : MetaText.parse((String) a[0]);
            case "hasLocalizedName" -> {
                return false;
            }
            case "getLocalizedName" -> {
                return MetaText.legacy(customName);
            }
            case "setLocalizedName" -> {
                return null;
            }
            case "hasLore" -> {
                return lore != null;
            }
            case "lore" -> {
                if (a.length == 0) {
                    return lore == null ? null : new ArrayList<>(lore);
                }
                setLore(texts(a[0]));
            }
            case "getLore" -> {
                return lore == null ? null
                        : lore.stream().map(MetaText::legacy).collect(Collectors.toCollection(ArrayList::new));
            }
            case "getLoreComponents" -> {
                return lore == null ? null
                        : lore.stream().map(MetaText::bungee).collect(Collectors.toCollection(ArrayList::new));
            }
            case "setLore" -> setLore(a[0] == null ? List.of() : MetaText.parse((List<?>) a[0]));
            case "setLoreComponents" -> {
                List<Component> lines = new ArrayList<>();
                if (a[0] instanceof List<?> given) {
                    given.forEach(line -> lines.add(line == null ? Component.empty()
                            : MetaText.adventure((BaseComponent[]) line)));
                }
                setLore(lines);
            }
            default -> {
                return MetaComponents.UNHANDLED;
            }
        }
        return null;
    }

    private static List<Component> texts(@Nullable Object lines) {
        List<Component> out = new ArrayList<>();
        if (lines instanceof List<?> given) {
            given.forEach(line -> out.add(line instanceof Component text ? text : Component.empty()));
        }
        return out;
    }

    private void setLore(List<Component> lines) {
        lore = lines.isEmpty() ? null : lines;
    }

    private static Enchantment enchantment(@Nullable Object given) {
        Preconditions.checkArgument(given != null, "Enchantment cannot be null");
        return (Enchantment) given;
    }

    // Enchantments with damage and repairs then flags and attributes.
    @SuppressWarnings("unchecked")
    private @Nullable Object settings(String name, Object[] a) {
        switch (name) {
            case "hasEnchants" -> {
                return !enchants.isEmpty();
            }
            case "hasEnchant" -> {
                return enchants.containsKey(enchantment(a[0]));
            }
            case "getEnchantLevel" -> {
                return enchants.getOrDefault(enchantment(a[0]), 0);
            }
            case "getEnchants" -> {
                return Collections.unmodifiableMap(sortedCopy(enchants));
            }
            case "addEnchant" -> {
                enchantment(a[0]);
                return MetaKinds.add(enchants, a);
            }
            case "removeEnchant" -> {
                return enchants.remove(enchantment(a[0])) != null;
            }
            case "removeEnchantments" -> enchants.clear();
            case "hasConflictingEnchant" -> {
                return a[0] != null && MetaKinds.conflicts(enchants, (Enchantment) a[0]);
            }
            case "isUnbreakable" -> {
                return unbreakable;
            }
            case "setUnbreakable" -> unbreakable = (Boolean) a[0];
            case "hasDamage" -> {
                return damage != null && damage > 0;
            }
            case "hasDamageValue" -> {
                return damage != null;
            }
            case "getDamage" -> {
                return damage == null ? 0 : damage;
            }
            case "setDamage" -> {
                int value = (Integer) a[0];
                Preconditions.checkArgument(value >= 0, "argument damage must be non-negative: %s", value);
                Preconditions.checkArgument(!(raw.get("max_damage") instanceof Number most) || value <= most.intValue(),
                        "Damage cannot exceed max damage");
                damage = value;
            }
            case "resetDamage" -> damage = null;
            case "hasRepairCost" -> {
                return repairCost > 0;
            }
            case "getRepairCost" -> {
                return repairCost;
            }
            case "setRepairCost" -> repairCost = (Integer) a[0];
            case "addItemFlags" -> MetaProperties.setFlags(raw, (ItemFlag[]) a[0], true);
            case "removeItemFlags" -> MetaProperties.setFlags(raw, (ItemFlag[]) a[0], false);
            case "getItemFlags" -> {
                return MetaProperties.flags(raw);
            }
            case "hasItemFlag" -> {
                return MetaProperties.flags(raw).contains((ItemFlag) a[0]);
            }
            case "hasAttributeModifiers" -> {
                return !attributes.all().isEmpty();
            }
            case "getAttributeModifiers" -> {
                return a.length == 0 ? attributes.view() : a[0] instanceof EquipmentSlot slot ? attributes.of(slot)
                        : attributes.of((Attribute) a[0]);
            }
            case "addAttributeModifier" -> {
                return attributes.add((Attribute) a[0], (AttributeModifier) a[1]);
            }
            case "setAttributeModifiers" -> attributes.replace((Multimap<Attribute, AttributeModifier>) a[0]);
            case "removeAttributeModifier" -> {
                return a.length == 2 ? attributes.remove((Attribute) a[0], (AttributeModifier) a[1])
                        : a[0] instanceof EquipmentSlot slot ? attributes.remove(slot)
                        : attributes.remove((Attribute) a[0]);
            }
            default -> {
                return MetaComponents.UNHANDLED;
            }
        }
        return null;
    }

    private static Map<Enchantment, Integer> sortedCopy(Map<Enchantment, Integer> from) {
        Map<Enchantment, Integer> out = MetaKinds.sorted();
        out.putAll(from);
        return out;
    }

    // The block state a block item places.
    private @Nullable Object blockState(String name, Object[] a) {
        Material of = kind == MetaKind.SHIELD ? MetaBlocks.banner(raw.get("base_color")) : block;
        List<String> owned = kind == MetaKind.SHIELD ? List.of("base_color", "banner_patterns") : kind.components();
        switch (name) {
            case "hasBlockState" -> {
                return owned.stream().anyMatch(raw::containsKey);
            }
            case "clearBlockState" -> owned.forEach(raw::remove);
            case "getBlockState" -> {
                return MetaBlocks.state(of, raw, customName, kind == MetaKind.SHIELD);
            }
            case "setBlockState" -> {
                Preconditions.checkArgument(a[0] != null, "blockState must not be null");
                BlockState state = (BlockState) a[0];
                Map<String, Object> held = MetaBlocks.components(state, of, kind == MetaKind.SHIELD);
                owned.forEach(raw::remove);
                Object named = held.remove("custom_name");
                if (named != null) {
                    customName = MetaComponents.nbtToComponent(named);
                }
                raw.putAll(held);
            }
            default -> {
                return MetaComponents.UNHANDLED;
            }
        }
        return null;
    }

    @Override
    public String toString() {
        return "ItemMetaHandler" + Arrays.toString(new Object[] {kind, components()});
    }
}
