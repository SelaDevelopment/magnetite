package dev.magnetite.bridge.lifecycle;

import io.papermc.paper.plugin.lifecycle.event.LifecycleEvent;
import io.papermc.paper.plugin.lifecycle.event.LifecycleEventOwner;
import io.papermc.paper.plugin.lifecycle.event.registrar.Registrar;
import io.papermc.paper.plugin.lifecycle.event.registrar.ReloadableRegistrarEvent;
import io.papermc.paper.plugin.lifecycle.event.types.LifecycleEventType;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.function.Consumer;
import java.util.function.Function;
import org.bukkit.plugin.Plugin;
import org.jspecify.annotations.Nullable;

/** Every lifecycle event type the API created, and the code that fires them. */
public final class Lifecycle {

    private static final List<EventType<?, ?, ?>> TYPES = new CopyOnWriteArrayList<>();
    private static final Map<String, EventType<?, ?, ?>> NAMED = new ConcurrentHashMap<>();

    private Lifecycle() {
    }

    /** Returns the type with a name, creating it once. */
    @SuppressWarnings("unchecked")
    public static <T extends EventType<?, ?, ?>> T named(String name, Function<String, T> create) {
        return (T) NAMED.computeIfAbsent(name, n -> {
            T type = create.apply(n);
            TYPES.add(type);
            return type;
        });
    }

    /** Creates a type that is not shared by name. */
    public static <T extends EventType<?, ?, ?>> T add(T type) {
        TYPES.add(type);
        return type;
    }

    /** Drops every handler a plugin registered, called when it is disabled. */
    public static void unregister(Plugin plugin) {
        for (EventType<?, ?, ?> type : TYPES) {
            type.unregister(plugin);
        }
    }

    /** Tells whether a type has handlers. */
    public static boolean hasHandlers(LifecycleEventType<?, ?, ?> type) {
        return type instanceof EventType<?, ?, ?> known && known.hasHandlers();
    }

    /** Tells whether a type has handlers of one owner kind. */
    public static boolean hasHandlers(LifecycleEventType<?, ?, ?> type, Class<?> ownerKind) {
        return type instanceof EventType<?, ?, ?> known && known.hasHandlersOf(ownerKind);
    }

    /** Drops the handlers every owner of one kind registered, for every type. */
    public static void unregisterAll(Class<?> ownerKind) {
        for (EventType<?, ?, ?> type : TYPES) {
            type.unregisterAll(ownerKind);
        }
    }

    /** Fires a registrar event to the handlers of one owner kind. */
    @SuppressWarnings({"unchecked", "rawtypes"})
    public static <R extends Registrar> void fireRegistrar(LifecycleEventType<?, ?, ?> type, R registrar,
            Class<?> ownerType, ReloadableRegistrarEvent.Cause cause,
            Consumer<@Nullable LifecycleEventOwner> context) {
        if (!(type instanceof EventType known)) {
            return;
        }
        LifecycleEvent event = new RegistrarEvent<>(registrar, cause);
        known.fire(event, owner -> ownerType.isInstance(owner)
                && !(owner instanceof Plugin plugin && !plugin.isEnabled()), (Consumer) context);
    }

    /** Registrar event of one firing. */
    private record RegistrarEvent<R extends Registrar>(R registrar, ReloadableRegistrarEvent.Cause cause)
            implements ReloadableRegistrarEvent<R> {
    }
}
