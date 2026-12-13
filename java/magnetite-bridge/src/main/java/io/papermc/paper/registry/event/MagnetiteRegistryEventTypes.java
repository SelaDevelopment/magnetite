package io.papermc.paper.registry.event;

import dev.magnetite.bridge.lifecycle.Lifecycle;
import dev.magnetite.bridge.lifecycle.PrioritizedType;
import dev.magnetite.bridge.lifecycle.RegistryEntryType;
import io.papermc.paper.plugin.bootstrap.BootstrapContext;
import io.papermc.paper.plugin.lifecycle.event.types.LifecycleEventType;
import io.papermc.paper.registry.RegistryBuilder;
import io.papermc.paper.registry.RegistryElement;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.event.type.RegistryEntryAddEventType;

/** Registry event type service for the Paper API. */
public final class MagnetiteRegistryEventTypes implements RegistryEventTypeProvider {

    /** Creates the service. Called by the service loader. */
    public MagnetiteRegistryEventTypes() {
    }

    @Override
    public <API extends RegistryElement.Modifiable<API, E, B>, E, B extends RegistryBuilder<API>>
            RegistryEntryAddEventType<API, B> registryEntryAdd(RegistryKey<API> key) {
        return Lifecycle.named("registry_entry_add/" + key.key().asString(), RegistryEntryType::new);
    }

    @Override
    public <API extends RegistryElement.Modifiable<API, E, B>, E, B extends RegistryBuilder<API>>
            LifecycleEventType.Prioritizable<BootstrapContext, RegistryComposeEvent<API, B>> registryCompose(
            RegistryKey<API> key) {
        return Lifecycle.named("registry_compose/" + key.key().asString(),
                name -> new PrioritizedType<>(name, BootstrapContext.class));
    }
}
