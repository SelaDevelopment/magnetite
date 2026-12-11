package io.papermc.paper.registry.event;

import dev.magnetite.bridge.lifecycle.Lifecycle;
import dev.magnetite.bridge.lifecycle.PrioritizedType;
import dev.magnetite.bridge.lifecycle.RegistryEntryType;
import io.papermc.paper.plugin.bootstrap.BootstrapContext;
import io.papermc.paper.plugin.lifecycle.event.types.LifecycleEventType;
import io.papermc.paper.registry.RegistryBuilder;
import io.papermc.paper.registry.event.type.RegistryEntryAddEventType;

/** Registry event type service for the Paper API. */
public final class MagnetiteRegistryEventTypes implements RegistryEventTypeProvider {

    /** Creates the service. Called by the service loader. */
    public MagnetiteRegistryEventTypes() {
    }

    @Override
    public <T, B extends RegistryBuilder<T>> RegistryEntryAddEventType<T, B> registryEntryAdd(
            RegistryEventProvider<T, B> type) {
        return Lifecycle.named("registry_entry_add/" + type.registryKey().key().asString(),
                RegistryEntryType::new);
    }

    @Override
    public <T, B extends RegistryBuilder<T>> LifecycleEventType.Prioritizable<BootstrapContext, RegistryComposeEvent<T, B>> registryCompose(
            RegistryEventProvider<T, B> type) {
        return Lifecycle.named("registry_compose/" + type.registryKey().key().asString(),
                name -> new PrioritizedType<>(name, BootstrapContext.class));
    }
}
