package io.papermc.paper.plugin.lifecycle.event.types;

import dev.magnetite.bridge.lifecycle.Lifecycle;
import dev.magnetite.bridge.lifecycle.MonitorType;
import dev.magnetite.bridge.lifecycle.PrioritizedType;
import io.papermc.paper.plugin.bootstrap.BootstrapContext;
import io.papermc.paper.plugin.lifecycle.event.LifecycleEvent;
import io.papermc.paper.plugin.lifecycle.event.LifecycleEventOwner;
import io.papermc.paper.plugin.lifecycle.event.registrar.ReloadableRegistrarEvent;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.tag.PostFlattenTagRegistrar;
import io.papermc.paper.tag.PreFlattenTagRegistrar;

/** Lifecycle event type service for the Paper API. */
public final class MagnetiteLifecycleTypes implements LifecycleEventTypeProvider, TagEventTypeProvider {

    /** Creates the service. Called by the service loader. */
    public MagnetiteLifecycleTypes() {
    }

    @Override
    public <O extends LifecycleEventOwner, E extends LifecycleEvent> LifecycleEventType.Monitorable<O, E> monitor(
            String name, Class<? extends O> ownerType) {
        return Lifecycle.add(new MonitorType<>(name, ownerType));
    }

    @Override
    public <O extends LifecycleEventOwner, E extends LifecycleEvent> LifecycleEventType.Prioritizable<O, E> prioritized(
            String name, Class<? extends O> ownerType) {
        return Lifecycle.add(new PrioritizedType<>(name, ownerType));
    }

    @Override
    public TagEventTypeProvider tagProvider() {
        return this;
    }

    // Tag events never fire since Rust owns tags, but registering handlers works.
    @Override
    public <T> LifecycleEventType.Prioritizable<BootstrapContext, ReloadableRegistrarEvent<PreFlattenTagRegistrar<T>>> preFlatten(
            RegistryKey<T> registryKey) {
        return Lifecycle.named("tags_pre_flatten/" + registryKey.key().asString(),
                name -> new PrioritizedType<>(name, BootstrapContext.class));
    }

    @Override
    public <T> LifecycleEventType.Prioritizable<BootstrapContext, ReloadableRegistrarEvent<PostFlattenTagRegistrar<T>>> postFlatten(
            RegistryKey<T> registryKey) {
        return Lifecycle.named("tags_post_flatten/" + registryKey.key().asString(),
                name -> new PrioritizedType<>(name, BootstrapContext.class));
    }
}
