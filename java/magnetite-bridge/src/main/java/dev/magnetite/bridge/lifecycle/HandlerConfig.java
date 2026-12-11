package dev.magnetite.bridge.lifecycle;

import io.papermc.paper.plugin.lifecycle.event.LifecycleEvent;
import io.papermc.paper.plugin.lifecycle.event.LifecycleEventOwner;
import io.papermc.paper.plugin.lifecycle.event.handler.LifecycleEventHandler;
import io.papermc.paper.plugin.lifecycle.event.handler.configuration.MonitorLifecycleEventHandlerConfiguration;
import io.papermc.paper.plugin.lifecycle.event.handler.configuration.PrioritizedLifecycleEventHandlerConfiguration;

/** Handler configuration for every lifecycle event type. */
public class HandlerConfig<O extends LifecycleEventOwner, E extends LifecycleEvent>
        implements MonitorLifecycleEventHandlerConfiguration<O>, PrioritizedLifecycleEventHandlerConfiguration<O> {

    private final EventType<?, ?, ?> type;
    private final LifecycleEventHandler<? super E> handler;
    private int priority;
    private boolean monitor;

    /** Creates a configuration. */
    protected HandlerConfig(EventType<?, ?, ?> type, LifecycleEventHandler<? super E> handler) {
        this.type = type;
        this.handler = handler;
    }

    @Override
    public HandlerConfig<O, E> priority(int priority) {
        this.priority = priority;
        this.monitor = false;
        return this;
    }

    @Override
    public HandlerConfig<O, E> monitor() {
        this.monitor = true;
        return this;
    }

    LifecycleEventHandler<? super E> handler() {
        return handler;
    }

    int priority() {
        return priority;
    }

    boolean isMonitor() {
        return monitor;
    }

    /** Registers the handler for an owner. */
    void register(Object owner) {
        type.register(owner, this);
    }
}
