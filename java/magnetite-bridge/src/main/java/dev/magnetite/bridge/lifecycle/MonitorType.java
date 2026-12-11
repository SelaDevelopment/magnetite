package dev.magnetite.bridge.lifecycle;

import io.papermc.paper.plugin.lifecycle.event.LifecycleEvent;
import io.papermc.paper.plugin.lifecycle.event.LifecycleEventOwner;
import io.papermc.paper.plugin.lifecycle.event.handler.LifecycleEventHandler;
import io.papermc.paper.plugin.lifecycle.event.handler.configuration.MonitorLifecycleEventHandlerConfiguration;
import io.papermc.paper.plugin.lifecycle.event.types.LifecycleEventType;

/** A lifecycle event type whose handlers run in registration order, monitors last. */
public final class MonitorType<O extends LifecycleEventOwner, E extends LifecycleEvent>
        extends EventType<O, E, MonitorLifecycleEventHandlerConfiguration<O>>
        implements LifecycleEventType.Monitorable<O, E> {

    /** Creates a type. */
    public MonitorType(String name, Class<?> ownerType) {
        super(name, ownerType);
    }

    @Override
    public MonitorLifecycleEventHandlerConfiguration<O> newHandler(LifecycleEventHandler<? super E> handler) {
        return config(handler);
    }
}
