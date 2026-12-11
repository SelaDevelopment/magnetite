package dev.magnetite.bridge.lifecycle;

import io.papermc.paper.plugin.lifecycle.event.LifecycleEventManager;
import io.papermc.paper.plugin.lifecycle.event.LifecycleEventOwner;
import io.papermc.paper.plugin.lifecycle.event.handler.configuration.LifecycleEventHandlerConfiguration;
import java.util.function.BooleanSupplier;

/** Lifecycle manager of one plugin or bootstrap context. */
public final class LifecycleManager<O extends LifecycleEventOwner> implements LifecycleEventManager<O> {

    private final O owner;
    private final BooleanSupplier open;

    /** Creates the manager. */
    public LifecycleManager(O owner, BooleanSupplier open) {
        this.owner = owner;
        this.open = open;
    }

    @Override
    public void registerEventHandler(LifecycleEventHandlerConfiguration<? super O> configuration) {
        if (!open.getAsBoolean()) {
            throw new IllegalStateException("Cannot register lifecycle event handlers");
        }
        if (!(configuration instanceof HandlerConfig<?, ?> config)) {
            throw new IllegalArgumentException("Unknown lifecycle handler configuration " + configuration);
        }
        config.register(owner);
    }
}
