package dev.magnetite.bridge.lifecycle;

import io.papermc.paper.plugin.lifecycle.event.LifecycleEvent;
import io.papermc.paper.plugin.lifecycle.event.LifecycleEventOwner;
import io.papermc.paper.plugin.lifecycle.event.handler.LifecycleEventHandler;
import io.papermc.paper.plugin.lifecycle.event.handler.configuration.LifecycleEventHandlerConfiguration;
import io.papermc.paper.plugin.lifecycle.event.types.LifecycleEventType;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.function.Consumer;
import java.util.function.Predicate;
import java.util.logging.Level;
import java.util.logging.Logger;
import org.bukkit.plugin.Plugin;

/** One lifecycle event type and its handlers in run order. */
public abstract class EventType<O extends LifecycleEventOwner, E extends LifecycleEvent,
        C extends LifecycleEventHandlerConfiguration<O>> implements LifecycleEventType<O, E, C> {

    private static final Logger LOGGER = Logger.getLogger("Magnetite");

    /** One registered handler. */
    record Registered<O, E>(O owner, LifecycleEventHandler<? super E> handler, int priority, boolean monitor) {
    }

    private static final Comparator<Registered<?, ?>> ORDER = Comparator
            .comparing((Registered<?, ?> r) -> r.monitor())
            .thenComparingInt(r -> r.monitor() ? 0 : r.priority());

    private final String name;
    private final Class<?> ownerType;
    private final List<Registered<O, E>> handlers = new ArrayList<>();

    /** Creates a type. */
    protected EventType(String name, Class<?> ownerType) {
        this.name = name;
        this.ownerType = ownerType;
    }

    @Override
    public final String name() {
        return name;
    }

    /** Builds the configuration for a new handler. */
    protected final HandlerConfig<O, E> config(LifecycleEventHandler<? super E> handler) {
        return new HandlerConfig<>(this, handler);
    }

    /** Adds a handler. */
    @SuppressWarnings("unchecked")
    final void register(Object owner, HandlerConfig<?, ?> config) {
        if (!ownerType.isInstance(owner)) {
            throw new IllegalArgumentException("You cannot register a handler for the " + name
                    + " lifecycle event from " + owner + ", it needs a " + ownerType.getSimpleName());
        }
        HandlerConfig<O, E> typed = (HandlerConfig<O, E>) config;
        synchronized (handlers) {
            handlers.add(new Registered<>((O) owner, typed.handler(), typed.priority(), typed.isMonitor()));
            handlers.sort(ORDER);
        }
    }

    /** Drops the handlers of a plugin. */
    final void unregister(Plugin plugin) {
        synchronized (handlers) {
            handlers.removeIf(r -> r.owner() == plugin);
        }
    }

    /** Runs the handlers whose owner passes the filter. */
    final void fire(E event, Predicate<Object> owners, Consumer<O> context) {
        List<Registered<O, E>> snapshot;
        synchronized (handlers) {
            snapshot = List.copyOf(handlers);
        }
        for (Registered<O, E> r : snapshot) {
            if (!owners.test(r.owner())) {
                continue;
            }
            try {
                context.accept(r.owner());
                r.handler().run(event);
            } catch (Throwable t) {
                LOGGER.log(Level.SEVERE, "Could not run '" + name + "' lifecycle event handler from "
                        + r.owner().getPluginMeta().getDisplayName(), t);
            } finally {
                context.accept(null);
            }
        }
    }

    /** Tells whether any handler is registered. */
    final boolean hasHandlers() {
        synchronized (handlers) {
            return !handlers.isEmpty();
        }
    }

    /** Tells whether an owner of one kind registered a handler. */
    final boolean hasHandlersOf(Class<?> ownerKind) {
        synchronized (handlers) {
            return handlers.stream().anyMatch(r -> ownerKind.isInstance(r.owner()));
        }
    }

    /** Drops the handlers of every owner of one kind. */
    final void unregisterAll(Class<?> ownerKind) {
        synchronized (handlers) {
            handlers.removeIf(r -> ownerKind.isInstance(r.owner()));
        }
    }

    @Override
    public String toString() {
        return "LifecycleEventType{" + name + "}";
    }
}
