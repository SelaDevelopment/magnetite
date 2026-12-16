package dev.magnetite.bridge.inventory;

import com.google.common.base.Preconditions;
import com.google.common.collect.ImmutableList;
import com.google.common.collect.ImmutableMultimap;
import com.google.common.collect.LinkedHashMultimap;
import com.google.common.collect.Multimap;
import dev.magnetite.bridge.nbt.Nbt;
import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import java.util.Map;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.attribute.Attribute;
import org.bukkit.attribute.AttributeModifier;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.EquipmentSlotGroup;
import org.jspecify.annotations.Nullable;

/** The attribute modifiers of an item meta. */
final class MetaAttributes {

    // Nothing means that the item keeps its own modifiers.
    private @Nullable Multimap<Attribute, AttributeModifier> held;

    /** Tells whether the meta names its modifiers. */
    boolean set() {
        return held != null;
    }

    /** Takes over the modifiers of another meta. */
    void copy(MetaAttributes from) {
        held = from.held == null ? null : LinkedHashMultimap.create(from.held);
    }

    /** Returns the modifiers. */
    Multimap<Attribute, AttributeModifier> all() {
        return held == null ? ImmutableMultimap.of() : held;
    }

    private Multimap<Attribute, AttributeModifier> edit() {
        Multimap<Attribute, AttributeModifier> now = held;
        if (now == null) {
            now = LinkedHashMultimap.create();
            held = now;
        }
        return now;
    }

    /** Returns every modifier or nothing. */
    @Nullable Multimap<Attribute, AttributeModifier> view() {
        return all().isEmpty() ? null : ImmutableMultimap.copyOf(all());
    }

    /** Returns the modifiers of a slot. */
    Multimap<Attribute, AttributeModifier> of(EquipmentSlot slot) {
        Multimap<Attribute, AttributeModifier> out = LinkedHashMultimap.create();
        all().forEach((attribute, modifier) -> {
            if (modifier.getSlotGroup().test(slot)) {
                out.put(attribute, modifier);
            }
        });
        return out;
    }

    /** Returns the modifiers of an attribute or nothing. */
    @Nullable Collection<AttributeModifier> of(@Nullable Attribute attribute) {
        Preconditions.checkArgument(attribute != null, "Attribute cannot be null");
        return all().containsKey(attribute) ? ImmutableList.copyOf(all().get(attribute)) : null;
    }

    /** Adds a modifier. */
    boolean add(@Nullable Attribute attribute, @Nullable AttributeModifier modifier) {
        Preconditions.checkArgument(attribute != null, "Attribute cannot be null");
        Preconditions.checkArgument(modifier != null, "AttributeModifier cannot be null");
        for (AttributeModifier other : all().get(attribute)) {
            Preconditions.checkArgument(!modifier.getKey().equals(other.getKey()),
                    "Cannot register AttributeModifier. Modifier is already applied! %s", modifier);
        }
        return edit().put(attribute, modifier);
    }

    /** Replaces every modifier. */
    void replace(@Nullable Multimap<?, ?> next) {
        if (next == null) {
            held = null;
            return;
        }
        Multimap<Attribute, AttributeModifier> all = LinkedHashMultimap.create();
        next.entries().forEach(e -> {
            if (e.getKey() instanceof Attribute attribute && e.getValue() instanceof AttributeModifier modifier) {
                all.put(attribute, modifier);
            }
        });
        held = all;
    }

    /** Removes every modifier of an attribute. */
    boolean remove(@Nullable Attribute attribute) {
        Preconditions.checkArgument(attribute != null, "Attribute cannot be null");
        return held != null && !held.removeAll(attribute).isEmpty();
    }

    /** Removes every modifier of a slot. */
    boolean remove(EquipmentSlot slot) {
        return held != null && held.entries().removeIf(e -> e.getValue().getSlotGroup().test(slot));
    }

    /** Removes one modifier. */
    boolean remove(@Nullable Attribute attribute, @Nullable AttributeModifier modifier) {
        Preconditions.checkArgument(attribute != null, "Attribute cannot be null");
        Preconditions.checkArgument(modifier != null, "AttributeModifier cannot be null");
        return held != null && held.entries().removeIf(e -> e.getKey().equals(attribute)
                && e.getValue().getKey().equals(modifier.getKey()));
    }

    /** Writes the saved form. */
    List<Object> toNbt() {
        List<Object> list = new ArrayList<>();
        all().forEach((attribute, modifier) -> {
            Map<String, Object> tag = Nbt.compound();
            tag.put("type", attribute.getKey().toString());
            tag.put("id", modifier.getKey().toString());
            tag.put("amount", modifier.getAmount());
            tag.put("operation", switch (modifier.getOperation()) {
                case ADD_NUMBER -> "add_value";
                case ADD_SCALAR -> "add_multiplied_base";
                case MULTIPLY_SCALAR_1 -> "add_multiplied_total";
            });
            if (modifier.getSlotGroup() != EquipmentSlotGroup.ANY) {
                tag.put("slot", modifier.getSlotGroup().toString());
            }
            list.add(tag);
        });
        return list;
    }

    /** Reads the saved form. */
    void fromNbt(List<?> list) {
        Multimap<Attribute, AttributeModifier> all = LinkedHashMultimap.create();
        for (Object o : list) {
            Map<String, Object> tag = ComponentAdapters.map(o);
            NamespacedKey type = MetaComponents.key(tag.get("type"));
            NamespacedKey id = MetaComponents.key(tag.get("id"));
            Attribute attribute = type == null ? null : Registry.ATTRIBUTE.get(type);
            if (attribute == null || id == null || !(tag.get("amount") instanceof Number amount)) {
                continue;
            }
            AttributeModifier.Operation operation = switch (String.valueOf(tag.get("operation"))) {
                case "add_multiplied_base" -> AttributeModifier.Operation.ADD_SCALAR;
                case "add_multiplied_total" -> AttributeModifier.Operation.MULTIPLY_SCALAR_1;
                default -> AttributeModifier.Operation.ADD_NUMBER;
            };
            EquipmentSlotGroup slot = tag.get("slot") instanceof String name ? EquipmentSlotGroup.getByName(name) : null;
            all.put(attribute, new AttributeModifier(id, amount.doubleValue(), operation,
                    slot == null ? EquipmentSlotGroup.ANY : slot));
        }
        held = all;
    }

    @Override
    public boolean equals(@Nullable Object other) {
        return other instanceof MetaAttributes o && set() == o.set() && all().equals(o.all());
    }

    @Override
    public int hashCode() {
        return all().hashCode();
    }
}
