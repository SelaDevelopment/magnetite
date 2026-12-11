package dev.magnetite.bridge.inventory;

import io.papermc.paper.datacomponent.DataComponentType;
import java.util.Collections;
import java.util.LinkedHashSet;
import java.util.Map;
import java.util.Set;
import org.bukkit.inventory.ItemType;
import org.jspecify.annotations.Nullable;

/** The default components of item types, like vanilla prototype components, read once. */
public final class ItemDefaults {

    private ItemDefaults() {
    }

    private static Map<String, Object> of(ItemType item) {
        return ComponentStore.prototype(item.getKey().toString());
    }

    /** Reads a default value. */
    @SuppressWarnings("unchecked")
    public static <T> @Nullable T get(ItemType item, DataComponentType.Valued<T> type) {
        ComponentType known = ComponentRegistry.get().byName(type.getKey().toString());
        if (!(known instanceof ComponentType.WithValue<?> valued)) {
            throw new IllegalArgumentException("Unknown data component type " + type);
        }
        Object nbt = of(item).get(known.name());
        return nbt == null ? null : ((ComponentType.WithValue<T>) valued).read(nbt);
    }

    /** Tells whether an item type has a default for a component type. */
    public static boolean has(ItemType item, DataComponentType type) {
        return of(item).containsKey(type.getKey().toString());
    }

    /** Lists the component types an item type has defaults for. */
    public static Set<DataComponentType> types(ItemType item) {
        Set<DataComponentType> out = new LinkedHashSet<>();
        for (String name : of(item).keySet()) {
            ComponentType t = ComponentRegistry.get().byName(name);
            if (t != null) {
                out.add(t);
            }
        }
        return Collections.unmodifiableSet(out);
    }
}
