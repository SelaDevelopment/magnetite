package dev.magnetite.bridge.bootstrap;

import com.google.gson.JsonObject;
import io.papermc.paper.registry.RegistryBuilder;
import io.papermc.paper.registry.RegistryBuilderFactory;
import io.papermc.paper.registry.TypedKey;
import java.util.function.Function;
import net.kyori.adventure.key.Key;
import org.jspecify.annotations.Nullable;

/** Hands out one builder for a new entry. */
@SuppressWarnings("rawtypes")
final class EntryFactory implements RegistryBuilderFactory {

    private final EntryShape shape;
    private final Function<Key, @Nullable JsonObject> known;
    private @Nullable EntryBuilder made;

    EntryFactory(EntryShape shape, Function<Key, @Nullable JsonObject> known) {
        this.shape = shape;
        this.known = known;
    }

    private RegistryBuilder make(JsonObject data) {
        if (made != null) {
            throw new IllegalStateException("Already created a builder");
        }
        EntryBuilder builder = new EntryBuilder(shape, data);
        made = builder;
        return (RegistryBuilder) builder.builder();
    }

    @Override
    public RegistryBuilder empty() {
        return make(shape.blank());
    }

    @Override
    public RegistryBuilder copyFrom(TypedKey key) {
        JsonObject data = known.apply(key.key());
        if (data == null) {
            throw new IllegalArgumentException("Key " + key + " does not exist");
        }
        return make(data.deepCopy());
    }

    /** The data a plugin filled. */
    JsonObject finish() {
        EntryBuilder builder = made;
        if (builder == null) {
            throw new IllegalStateException("Builder not created yet");
        }
        return builder.finish();
    }
}
