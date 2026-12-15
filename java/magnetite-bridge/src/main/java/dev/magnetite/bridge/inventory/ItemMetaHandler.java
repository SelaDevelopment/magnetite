package dev.magnetite.bridge.inventory;

import com.google.common.collect.HashMultimap;
import com.google.common.collect.LinkedHashMultimap;
import com.google.common.collect.Multimap;
import dev.magnetite.bridge.Forwarding;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.Authlib;
import dev.magnetite.bridge.entity.AuthlibProfiles;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.persistence.MagnetitePersistentDataContainer;
import dev.magnetite.bridge.registry.Unimplemented;
import dev.magnetite.bridge.server.BungeeText;
import dev.magnetite.bridge.server.Text;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.ParameterizedType;
import java.lang.reflect.Proxy;
import java.lang.reflect.Type;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collection;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import net.kyori.adventure.text.Component;
import net.md_5.bungee.api.chat.BaseComponent;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.attribute.Attribute;
import org.bukkit.attribute.AttributeModifier;
import org.bukkit.enchantments.Enchantment;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.EquipmentSlotGroup;
import org.bukkit.inventory.ItemFlag;
import org.bukkit.inventory.meta.Damageable;
import org.bukkit.inventory.meta.ItemMeta;
import org.bukkit.inventory.meta.SkullMeta;
import org.jspecify.annotations.Nullable;

/** Item meta held in Java as a property bag behind a dynamic proxy. Not thread safe. */
@SuppressWarnings("deprecation")
public final class ItemMetaHandler implements InvocationHandler {

    private static final Set<String> TEXT = Set.of("itemName", "customName");
    private static final Set<String> TEXT_LISTS = Set.of("lore");

    private final Class<? extends ItemMeta> metaType;
    private final Map<String, Object> props = new LinkedHashMap<>();
    private final Map<Enchantment, Integer> enchants = new LinkedHashMap<>();
    private final MagnetitePersistentDataContainer pdc;
    // Components kept as NBT, by key without the namespace, such as profile and dyed_color.
    private final Map<String, Object> raw = new LinkedHashMap<>();
    private final Multimap<Attribute, AttributeModifier> attributes = LinkedHashMultimap.create();

    private ItemMetaHandler(Class<? extends ItemMeta> metaType, MagnetitePersistentDataContainer pdc) {
        this.metaType = metaType;
        this.pdc = pdc;
    }

    /** Creates an empty meta of a meta interface. */
    public static ItemMeta create(Class<? extends ItemMeta> metaType) {
        return proxy(new ItemMetaHandler(metaType, new MagnetitePersistentDataContainer()));
    }

    private static ItemMeta proxy(ItemMetaHandler handler) {
        // With Mojang authlib, skull meta is the CraftBukkit shaped class plugins reflect on.
        if (handler.metaType == SkullMeta.class
                && Authlib.present()) {
            return AuthlibProfiles.skullMeta(handler);
        }
        Set<Class<?>> interfaces = new LinkedHashSet<>();
        // Meta interfaces each narrow clone, so only plain meta can also be Damageable.
        interfaces.add(handler.metaType == ItemMeta.class ? Damageable.class : handler.metaType);
        return (ItemMeta) Proxy.newProxyInstance(ItemMetaHandler.class.getClassLoader(),
                interfaces.toArray(new Class<?>[0]), handler);
    }

    /** Returns the handler behind a meta made here. */
    public static @Nullable ItemMetaHandler of(@Nullable ItemMeta meta) {
        if (meta instanceof Forwarding forwarding
                && forwarding.backing() instanceof ItemMetaHandler handler) {
            return handler;
        }
        if (meta != null && Proxy.isProxyClass(meta.getClass())
                && Proxy.getInvocationHandler(meta) instanceof ItemMetaHandler handler) {
            return handler;
        }
        return null;
    }

    /** Copies a meta, keeping its interface. */
    public static ItemMeta copy(ItemMeta meta) {
        ItemMetaHandler source = of(meta);
        if (source == null) {
            return meta.clone();
        }
        return proxy(source.copyHandler());
    }

    /** Returns the meta interface. */
    public Class<? extends ItemMeta> metaType() {
        return metaType;
    }

    /** Tells whether nothing is set. */
    public boolean isEmpty() {
        return props.isEmpty() && enchants.isEmpty() && pdc.isEmpty() && raw.isEmpty()
                && attributes.isEmpty();
    }

    /** Returns a mutable copy of the enchantments in insertion order. */
    public Map<Enchantment, Integer> enchantments() {
        return new LinkedHashMap<>(enchants);
    }

    /** Returns the live persistent data container of the item. */
    public MagnetitePersistentDataContainer persistentData() {
        return pdc;
    }

    private static String json(@Nullable Object value) {
        return value instanceof Component component ? Text.toJson(component) : "";
    }

    /** Writes the meta record Rust applies to an item. */
    public byte[] toRecord() {
        Wire.Writer w = new Wire.Writer();
        w.text(json(props.get("customName"))).text(json(props.get("itemName")));
        List<?> lore = props.get("lore") instanceof List<?> l ? l : List.of();
        w.i32(lore.size());
        lore.forEach(line -> w.text(json(line)));
        w.i32(enchants.size());
        enchants.forEach((enchantment, level) -> w.text(enchantment.getKey().toString()).i32(level));
        w.i32(Boolean.TRUE.equals(props.get("unbreakable")) ? 1 : 0);
        w.i32(props.get("damage") instanceof Integer d ? d : -1);
        w.i32(props.get("repairCost") instanceof Integer c ? c : -1);
        Map<String, Object> out = new LinkedHashMap<>(raw);
        Map<String, Object> data = out.get("custom_data") instanceof Map<?, ?> m ? copyCompound(m) : Nbt.compound();
        if (pdc.isEmpty()) {
            data.remove("PublicBukkitValues");
        } else {
            data.put("PublicBukkitValues", pdc.toNbt());
        }
        if (data.isEmpty()) {
            out.remove("custom_data");
        } else {
            out.put("custom_data", data);
        }
        if (attributes.isEmpty()) {
            out.remove("attribute_modifiers");
        } else {
            out.put("attribute_modifiers", attributeList());
        }
        w.i32(out.size());
        out.forEach((key, value) -> w.text(key).bytes(Nbt.encode(value)));
        return w.toBytes();
    }

    /** Reads a meta record from Rust. */
    @SuppressWarnings({"deprecation", "removal"})
    public static ItemMeta fromRecord(Class<? extends ItemMeta> metaType, Wire.Reader in) {
        ItemMetaHandler h = new ItemMetaHandler(metaType, new MagnetitePersistentDataContainer());
        String name = in.text();
        if (!name.isEmpty()) {
            h.props.put("customName", Text.fromJson(name));
        }
        String itemName = in.text();
        if (!itemName.isEmpty()) {
            h.props.put("itemName", Text.fromJson(itemName));
        }
        int lines = in.i32();
        List<Component> lore = new ArrayList<>();
        for (int i = 0; i < lines; i++) {
            lore.add(Text.fromJson(in.text()));
        }
        if (!lore.isEmpty()) {
            h.props.put("lore", lore);
        }
        int count = in.i32();
        for (int i = 0; i < count; i++) {
            NamespacedKey key = NamespacedKey.fromString(in.text());
            int level = in.i32();
            Enchantment enchantment = key == null ? null : Registry.ENCHANTMENT.get(key);
            if (enchantment != null) {
                h.enchants.put(enchantment, level);
            }
        }
        if (in.i32() != 0) {
            h.props.put("unbreakable", true);
        }
        int damage = in.i32();
        if (damage >= 0) {
            h.props.put("damage", damage);
        }
        int repair = in.i32();
        if (repair >= 0) {
            h.props.put("repairCost", repair);
        }
        if (in.hasMore()) {
            int raws = in.i32();
            for (int i = 0; i < raws; i++) {
                String key = in.text();
                h.raw.put(key, Nbt.decode(in.bytes()));
            }
            if (h.raw.remove("custom_data") instanceof Map<?, ?> data) {
                Map<String, Object> rest = copyCompound(data);
                if (rest.remove("PublicBukkitValues") instanceof Map<?, ?> values) {
                    h.pdc.copyFrom(MagnetitePersistentDataContainer.fromNbt(copyCompound(values)));
                }
                if (!rest.isEmpty()) {
                    h.raw.put("custom_data", rest);
                }
            }
            if (h.raw.remove("attribute_modifiers") instanceof List<?> list) {
                h.readAttributes(list);
            }
        }
        return proxy(h);
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> copyCompound(Map<?, ?> source) {
        return (Map<String, Object>) Nbt.decode(Nbt.encode(source));
    }

    private List<Object> attributeList() {
        List<Object> list = new ArrayList<>();
        for (Map.Entry<Attribute, AttributeModifier> entry : attributes.entries()) {
            AttributeModifier m = entry.getValue();
            Map<String, Object> tag = Nbt.compound();
            tag.put("type", entry.getKey().getKey().toString());
            tag.put("id", m.getKey().toString());
            tag.put("amount", m.getAmount());
            tag.put("operation", switch (m.getOperation()) {
                case ADD_NUMBER -> "add_value";
                case ADD_SCALAR -> "add_multiplied_base";
                case MULTIPLY_SCALAR_1 -> "add_multiplied_total";
            });
            tag.put("slot", m.getSlotGroup().toString());
            list.add(tag);
        }
        return list;
    }

    private void readAttributes(List<?> list) {
        for (Object o : list) {
            if (!(o instanceof Map<?, ?> tag)) {
                continue;
            }
            NamespacedKey type = NamespacedKey.fromString(String.valueOf(tag.get("type")));
            NamespacedKey id = NamespacedKey.fromString(String.valueOf(tag.get("id")));
            Attribute attribute = type == null ? null : Registry.ATTRIBUTE.get(type);
            if (attribute == null || id == null || !(tag.get("amount") instanceof Number amount)) {
                continue;
            }
            AttributeModifier.Operation op = switch (String.valueOf(tag.get("operation"))) {
                case "add_multiplied_base" -> AttributeModifier.Operation.ADD_SCALAR;
                case "add_multiplied_total" -> AttributeModifier.Operation.MULTIPLY_SCALAR_1;
                default -> AttributeModifier.Operation.ADD_NUMBER;
            };
            EquipmentSlotGroup slot = tag.get("slot") == null ? EquipmentSlotGroup.ANY
                    : EquipmentSlotGroup.getByName(String.valueOf(tag.get("slot")));
            attributes.put(attribute, new AttributeModifier(id, amount.doubleValue(), op,
                    slot == null ? EquipmentSlotGroup.ANY : slot));
        }
    }

    private ItemMetaHandler copyHandler() {
        ItemMetaHandler copy = new ItemMetaHandler(metaType, pdc.copy());
        copy.raw.putAll(copyCompound(raw));
        copy.attributes.putAll(attributes);
        for (Map.Entry<String, Object> entry : props.entrySet()) {
            Object value = entry.getValue();
            copy.props.put(entry.getKey(), value instanceof List<?> list ? new ArrayList<>(list) : value);
        }
        copy.enchants.putAll(enchants);
        return copy;
    }

    private boolean sameState(ItemMetaHandler other) {
        return metaType == other.metaType && props.equals(other.props) && enchants.equals(other.enchants)
                && pdc.equals(other.pdc) && attributes.equals(other.attributes)
                && Arrays.equals(Nbt.encode(raw), Nbt.encode(other.raw));
    }

    @Override
    public @Nullable Object invoke(Object proxy, Method method, Object @Nullable [] args) throws Throwable {
        String name = method.getName();
        int count = args == null ? 0 : args.length;
        Object first = count > 0 && args != null ? args[0] : null;
        switch (name) {
            case "equals" -> {
                ItemMetaHandler other = first instanceof ItemMeta meta ? of(meta) : null;
                return other != null && (other == this || sameState(other));
            }
            case "hashCode" -> {
                return Objects.hash(metaType, props, enchants);
            }
            case "toString" -> {
                return "MagnetiteItemMeta{type=" + metaType.getSimpleName() + ", props=" + props + "}";
            }
            case "clone" -> {
                return proxy(copyHandler());
            }
            case "getPersistentDataContainer" -> {
                return pdc;
            }
            case "hasEnchants" -> {
                return !enchants.isEmpty();
            }
            case "hasEnchant" -> {
                return enchants.containsKey((Enchantment) first);
            }
            case "getEnchantLevel" -> {
                return enchants.getOrDefault((Enchantment) first, 0);
            }
            case "getEnchants" -> {
                return Map.copyOf(enchants);
            }
            case "addEnchant" -> {
                if (args == null) {
                    break;
                }
                Integer previous = enchants.put((Enchantment) first, (Integer) args[1]);
                return previous == null || previous != (int) (Integer) args[1];
            }
            case "removeEnchant" -> {
                return enchants.remove((Enchantment) first) != null;
            }
            case "removeEnchantments" -> {
                enchants.clear();
                return null;
            }
            case "hasConflictingEnchant" -> {
                return false;
            }
            case "addItemFlags" -> {
                MetaProperties.setFlags(raw, (ItemFlag[]) Objects.requireNonNull(first), true);
                return null;
            }
            case "removeItemFlags" -> {
                MetaProperties.setFlags(raw, (ItemFlag[]) Objects.requireNonNull(first), false);
                return null;
            }
            case "getItemFlags" -> {
                return Set.copyOf(MetaProperties.flags(raw));
            }
            case "hasItemFlag" -> {
                return MetaProperties.flags(raw).contains((ItemFlag) first);
            }
            case "hasAttributeModifiers" -> {
                return !attributes.isEmpty();
            }
            case "getAttributeModifiers" -> {
                if (count == 0) {
                    return attributes.isEmpty() ? null : LinkedHashMultimap.create(attributes);
                }
                if (first instanceof Attribute a) {
                    return attributes.containsKey(a) ? List.copyOf(attributes.get(a)) : null;
                }
                Multimap<Attribute, AttributeModifier> slotted = HashMultimap.create();
                for (Map.Entry<Attribute, AttributeModifier> e : attributes.entries()) {
                    if (e.getValue().getSlotGroup().test((EquipmentSlot) first)) {
                        slotted.put(e.getKey(), e.getValue());
                    }
                }
                return slotted;
            }
            case "addAttributeModifier" -> {
                return attributes.put((Attribute) first, (AttributeModifier) args[1]);
            }
            case "setAttributeModifiers" -> {
                attributes.clear();
                if (first instanceof Multimap<?, ?> m) {
                    for (Map.Entry<?, ?> e : m.entries()) {
                        attributes.put((Attribute) e.getKey(), (AttributeModifier) e.getValue());
                    }
                }
                return null;
            }
            case "removeAttributeModifier" -> {
                if (count == 2) {
                    return attributes.remove((Attribute) first, args[1]);
                }
                if (first instanceof Attribute a) {
                    return !attributes.removeAll(a).isEmpty();
                }
                return attributes.entries().removeIf(
                        e -> e.getValue().getSlotGroup().test((EquipmentSlot) first));
            }
            // The older names of the custom name.
            case "getDisplayName", "getLocalizedName" -> {
                return legacy(props.get("customName"));
            }
            case "getItemName" -> {
                return legacy(props.get("itemName"));
            }
            case "setDisplayName" -> {
                store("customName", first);
                return null;
            }
            case "hasLocalizedName" -> {
                return false;
            }
            case "setLocalizedName" -> {
                return null;
            }
            case "getDisplayNameComponent" -> {
                return props.get("customName") instanceof Component c ? bungee(c) : new BaseComponent[0];
            }
            case "setDisplayNameComponent" -> {
                store("customName", first == null ? null : adventure((BaseComponent[]) first));
                return null;
            }
            case "getLoreComponents" -> {
                List<BaseComponent[]> lines = new ArrayList<>();
                if (props.get("lore") instanceof List<?> lore) {
                    lore.forEach(line -> lines.add(bungee((Component) line)));
                }
                return lines;
            }
            case "setLoreComponents" -> {
                List<Component> lines = new ArrayList<>();
                if (first instanceof List<?> lore) {
                    lore.forEach(line -> lines.add(adventure((BaseComponent[]) line)));
                }
                store("lore", lines.isEmpty() ? null : lines);
                return null;
            }
            case "hasDamage" -> {
                return props.get("damage") instanceof Integer damage && damage > 0;
            }
            case "hasDamageValue" -> {
                return props.containsKey("damage");
            }
            case "resetDamage" -> {
                props.remove("damage");
                return null;
            }
            case "serialize" -> {
                return serialize();
            }
            case "getAsString", "getAsComponentString" -> {
                return "[]";
            }
            default -> {
                // Generic property access below.
            }
        }
        Object shared = MetaProperties.handle(raw, name, args == null ? new Object[0] : args);
        if (shared != MetaComponents.UNHANDLED) {
            return shared;
        }
        if (metaType != ItemMeta.class && method.getDeclaringClass() != ItemMeta.class
                && method.getDeclaringClass() != Damageable.class) {
            Object typed = MetaComponents.handle(proxy, raw, metaType, method, args == null ? new Object[0] : args);
            if (typed != MetaComponents.UNHANDLED) {
                return typed;
            }
        }
        if (method.isDefault()) {
            return InvocationHandler.invokeDefault(proxy, method, args);
        }
        if (count == 0) {
            if (name.startsWith("has") && name.length() > 3) {
                Object value = props.get(property(name, 3));
                return value != null && !(value instanceof Collection<?> c && c.isEmpty());
            }
            if (name.startsWith("get") && name.length() > 3) {
                return convert(props.get(property(name, 3)), method);
            }
            if (name.startsWith("is") && name.length() > 2) {
                return convert(props.get(property(name, 2)), method);
            }
            if (method.getReturnType() != void.class) {
                return convert(props.get(name), method);
            }
        } else if (count == 1) {
            if (name.startsWith("set") && name.length() > 3) {
                store(property(name, 3), first);
                return method.getReturnType() == boolean.class ? Boolean.TRUE : null;
            }
            if (method.getReturnType() == void.class) {
                store(name, first);
                return null;
            }
        }
        throw Unimplemented.of(metaType.getSimpleName() + "." + name);
    }

    private static BaseComponent[] bungee(Component text) {
        return BungeeText.fromJson(Text.toJson(text));
    }

    private static Component adventure(BaseComponent[] text) {
        return Text.fromJson(BungeeText.toJson(text));
    }

    private static String legacy(@Nullable Object text) {
        return text instanceof Component component ? Text.toLegacy(component) : "";
    }

    private static String property(String name, int prefix) {
        String rest = name.substring(prefix);
        return Character.toLowerCase(rest.charAt(0)) + rest.substring(1);
    }

    private void store(String property, @Nullable Object value) {
        if (value == null) {
            props.remove(property);
            return;
        }
        if (TEXT.contains(property) && value instanceof String legacy) {
            props.put(property, Text.fromLegacy(legacy));
        } else if (TEXT_LISTS.contains(property) && value instanceof List<?> list) {
            List<Component> lines = new ArrayList<>();
            for (Object line : list) {
                lines.add(line instanceof Component component ? component : Text.fromLegacy(String.valueOf(line)));
            }
            props.put(property, lines);
        } else if (value instanceof List<?> list) {
            props.put(property, new ArrayList<>(list));
        } else {
            props.put(property, value);
        }
    }

    private static @Nullable Object convert(@Nullable Object value, Method method) {
        Class<?> type = method.getReturnType();
        if (value == null) {
            return defaultValue(type);
        }
        if (type == String.class && value instanceof Component component) {
            return Text.toLegacy(component);
        }
        if (type == Component.class && value instanceof String legacy) {
            return Text.fromLegacy(legacy);
        }
        if (value instanceof List<?> list && List.class.isAssignableFrom(type)) {
            boolean wantsStrings = elementType(method.getGenericReturnType()) == String.class;
            List<Object> out = new ArrayList<>();
            for (Object element : list) {
                out.add(wantsStrings && element instanceof Component component ? Text.toLegacy(component) : element);
            }
            return out;
        }
        if (type.isPrimitive() || wrapperOf(type) != null) {
            return value;
        }
        return type.isInstance(value) ? value : defaultValue(type);
    }

    private static @Nullable Type elementType(Type type) {
        if (type instanceof ParameterizedType parameterized && parameterized.getActualTypeArguments().length == 1) {
            return parameterized.getActualTypeArguments()[0];
        }
        return null;
    }

    private static @Nullable Class<?> wrapperOf(Class<?> type) {
        return type == Integer.class || type == Boolean.class || type == Double.class || type == Float.class
                || type == Long.class || type == Short.class || type == Byte.class ? type : null;
    }

    private static @Nullable Object defaultValue(Class<?> type) {
        if (type == boolean.class) {
            return false;
        }
        if (type == int.class || type == short.class || type == byte.class || type == long.class) {
            return type == long.class ? (Object) 0L : type == short.class ? (Object) (short) 0
                    : type == byte.class ? (Object) (byte) 0 : (Object) 0;
        }
        if (type == float.class) {
            return 0f;
        }
        if (type == double.class) {
            return 0d;
        }
        return null;
    }

    private Map<String, Object> serialize() {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("meta-type", metaType.getSimpleName().toUpperCase(Locale.ROOT));
        for (Map.Entry<String, Object> entry : props.entrySet()) {
            Object value = entry.getValue();
            if (value instanceof Component component) {
                out.put(entry.getKey(), Text.toJson(component));
            } else if (value instanceof List<?> list) {
                List<Object> plain = new ArrayList<>();
                for (Object element : list) {
                    plain.add(element instanceof Component component ? Text.toJson(component) : element);
                }
                out.put(entry.getKey(), plain);
            } else if (value instanceof String || value instanceof Number || value instanceof Boolean) {
                out.put(entry.getKey(), value);
            }
        }
        if (!enchants.isEmpty()) {
            Map<String, Integer> plain = new LinkedHashMap<>();
            enchants.forEach((enchantment, level) -> plain.put(enchantment.getKey().toString(), level));
            out.put("enchants", plain);
        }
        Set<ItemFlag> flags = MetaProperties.flags(raw);
        if (!flags.isEmpty()) {
            List<String> plain = new ArrayList<>();
            flags.forEach(flag -> plain.add(flag.name()));
            out.put("ItemFlags", plain);
        }
        return out;
    }
}
