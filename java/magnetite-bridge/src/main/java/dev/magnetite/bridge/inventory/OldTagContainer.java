package dev.magnetite.bridge.inventory;

import org.bukkit.NamespacedKey;
import org.bukkit.inventory.meta.tags.CustomItemTagContainer;
import org.bukkit.inventory.meta.tags.ItemTagAdapterContext;
import org.bukkit.inventory.meta.tags.ItemTagType;
import org.bukkit.persistence.PersistentDataAdapterContext;
import org.bukkit.persistence.PersistentDataContainer;
import org.bukkit.persistence.PersistentDataType;
import org.jspecify.annotations.Nullable;

/** The old custom tag view of a persistent data container. */
@SuppressWarnings({"deprecation", "removal"})
final class OldTagContainer implements CustomItemTagContainer {

    private final PersistentDataContainer data;

    /** Shows a persistent data container. */
    OldTagContainer(PersistentDataContainer data) {
        this.data = data;
    }

    private static ItemTagAdapterContext context(PersistentDataAdapterContext context) {
        return () -> new OldTagContainer(context.newPersistentDataContainer());
    }

    // An old tag type as a persistent data type.
    private record Type<T, Z>(ItemTagType<T, Z> type) implements PersistentDataType<Object, Z> {

        @Override
        @SuppressWarnings("unchecked")
        public Class<Object> getPrimitiveType() {
            Class<?> stored = type.getPrimitiveType();
            return (Class<Object>) (stored == CustomItemTagContainer.class ? PersistentDataContainer.class : stored);
        }

        @Override
        public Class<Z> getComplexType() {
            return type.getComplexType();
        }

        @Override
        public Object toPrimitive(Z complex, PersistentDataAdapterContext context) {
            T stored = type.toPrimitive(complex, context(context));
            return stored instanceof OldTagContainer old ? old.data : stored;
        }

        @Override
        public Z fromPrimitive(Object primitive, PersistentDataAdapterContext context) {
            Object stored = primitive instanceof PersistentDataContainer c ? new OldTagContainer(c) : primitive;
            return type.fromPrimitive(type.getPrimitiveType().cast(stored), context(context));
        }
    }

    @Override
    public <T, Z> void setCustomTag(NamespacedKey key, ItemTagType<T, Z> type, Z value) {
        data.set(key, new Type<>(type), value);
    }

    @Override
    public <T, Z> boolean hasCustomTag(NamespacedKey key, ItemTagType<T, Z> type) {
        return data.has(key, new Type<>(type));
    }

    @Override
    public <T, Z> @Nullable Z getCustomTag(NamespacedKey key, ItemTagType<T, Z> type) {
        return data.get(key, new Type<>(type));
    }

    @Override
    public void removeCustomTag(NamespacedKey key) {
        data.remove(key);
    }

    @Override
    public boolean isEmpty() {
        return data.isEmpty();
    }

    @Override
    public ItemTagAdapterContext getAdapterContext() {
        return context(data.getAdapterContext());
    }
}
