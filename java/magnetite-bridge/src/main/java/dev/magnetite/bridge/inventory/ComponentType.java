package dev.magnetite.bridge.inventory;

import dev.magnetite.bridge.registry.RegistryElements;
import io.papermc.paper.datacomponent.DataComponentType;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.tag.TagKey;
import net.kyori.adventure.key.Key;
import org.bukkit.NamespacedKey;
import org.jspecify.annotations.Nullable;

/** One vanilla data component type. */
abstract sealed class ComponentType implements DataComponentType
        permits ComponentType.WithValue, ComponentType.Flag, ComponentType.Other {

    private final NamespacedKey key;
    private final String name;
    private final boolean persistent;

    private ComponentType(NamespacedKey key, boolean persistent) {
        this.key = key;
        this.name = key.toString();
        this.persistent = persistent;
    }

    /** Creates the type of a component name. */
    static ComponentType of(NamespacedKey key, boolean persistent) {
        String name = key.toString();
        if (ComponentAdapters.NON_VALUED.contains(name)) {
            return new Flag(key, persistent);
        }
        ComponentAdapters.Adapter<?> adapter = ComponentAdapters.valued(name);
        return adapter == null ? new Other(key, persistent) : withValue(key, persistent, adapter);
    }

    private static <T> WithValue<T> withValue(NamespacedKey key, boolean persistent, ComponentAdapters.Adapter<T> adapter) {
        return new WithValue<>(key, persistent, adapter);
    }

    /** The full component name. */
    final String name() {
        return name;
    }

    @Override
    public final NamespacedKey getKey() {
        return key;
    }

    @Override
    public boolean is(TypedKey<DataComponentType> type) {
        return RegistryElements.is(this, type);
    }

    @Override
    public boolean is(Key type) {
        return RegistryElements.is(this, type);
    }

    @Override
    public boolean is(TagKey<DataComponentType> type) {
        return RegistryElements.is(this, type);
    }

    @Override
    public final boolean isPersistent() {
        return persistent;
    }

    @Override
    public final String toString() {
        return name;
    }

    /** A type with a Paper value. */
    static final class WithValue<T> extends ComponentType implements DataComponentType.Valued<T> {
        private final ComponentAdapters.Adapter<T> adapter;

        WithValue(NamespacedKey key, boolean persistent, ComponentAdapters.Adapter<T> adapter) {
            super(key, persistent);
            this.adapter = adapter;
        }

        @Nullable T read(Object nbt) {
            return adapter.read(nbt);
        }

        Object write(T value) {
            return adapter.write(value);
        }
    }

    /** A type that is only present or absent. */
    static final class Flag extends ComponentType implements DataComponentType.NonValued {
        Flag(NamespacedKey key, boolean persistent) {
            super(key, persistent);
        }
    }

    /** A type Paper gives no value, known by name. */
    static final class Other extends ComponentType {
        Other(NamespacedKey key, boolean persistent) {
            super(key, persistent);
        }
    }
}
