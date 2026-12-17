package dev.magnetite.bridge.lifecycle;

import io.papermc.paper.plugin.bootstrap.BootstrapContext;
import io.papermc.paper.plugin.lifecycle.event.handler.LifecycleEventHandler;
import io.papermc.paper.registry.RegistryBuilder;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.event.RegistryEntryAddEvent;
import io.papermc.paper.registry.event.type.RegistryEntryAddConfiguration;
import io.papermc.paper.registry.event.type.RegistryEntryAddEventType;
import java.util.function.Predicate;
import org.jspecify.annotations.Nullable;

/** The entry add event of one registry. */
public final class RegistryEntryType<T, B extends RegistryBuilder<T>>
        extends EventType<BootstrapContext, RegistryEntryAddEvent<T, B>, RegistryEntryAddConfiguration<T>>
        implements RegistryEntryAddEventType<T, B> {

    /** Creates the type. */
    public RegistryEntryType(String name) {
        super(name, BootstrapContext.class);
    }

    @Override
    public RegistryEntryAddConfiguration<T> newHandler(LifecycleEventHandler<? super RegistryEntryAddEvent<T, B>> handler) {
        return new Config<>(this, handler);
    }

    /** Configuration with a key filter. */
    static final class Config<T, E extends RegistryEntryAddEvent<T, ?>> extends HandlerConfig<BootstrapContext, E>
            implements RegistryEntryAddConfiguration<T> {

        private @Nullable Predicate<TypedKey<T>> filter;

        Config(EventType<?, ?, ?> type, LifecycleEventHandler<? super E> handler) {
            super(type, handler);
        }

        @Override
        LifecycleEventHandler<? super E> handler() {
            LifecycleEventHandler<? super E> handler = super.handler();
            Predicate<TypedKey<T>> wanted = filter;
            if (wanted == null) {
                return handler;
            }
            return event -> {
                if (wanted.test(event.key())) {
                    handler.run(event);
                }
            };
        }

        @Override
        public Config<T, E> filter(Predicate<TypedKey<T>> filter) {
            this.filter = filter;
            return this;
        }

        @Override
        public Config<T, E> priority(int priority) {
            super.priority(priority);
            return this;
        }

        @Override
        public Config<T, E> monitor() {
            super.monitor();
            return this;
        }
    }
}
