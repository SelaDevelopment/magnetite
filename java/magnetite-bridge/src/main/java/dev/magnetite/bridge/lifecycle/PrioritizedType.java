package dev.magnetite.bridge.lifecycle;

import io.papermc.paper.plugin.lifecycle.event.LifecycleEvent;
import io.papermc.paper.plugin.lifecycle.event.LifecycleEventOwner;
import io.papermc.paper.plugin.lifecycle.event.handler.LifecycleEventHandler;
import io.papermc.paper.plugin.lifecycle.event.handler.configuration.PrioritizedLifecycleEventHandlerConfiguration;
import io.papermc.paper.plugin.lifecycle.event.types.LifecycleEventType;

/** A lifecycle event type whose handlers take a priority. */
public final class PrioritizedType<O extends LifecycleEventOwner, E extends LifecycleEvent>
        extends EventType<O, E, PrioritizedLifecycleEventHandlerConfiguration<O>>
        implements LifecycleEventType.Prioritizable<O, E> {

    /** Creates a type. */
    public PrioritizedType(String name, Class<?> ownerType) {
        super(name, ownerType);
    }

    @Override
    public PrioritizedLifecycleEventHandlerConfiguration<O> newHandler(LifecycleEventHandler<? super E> handler) {
        return config(handler);
    }
}
