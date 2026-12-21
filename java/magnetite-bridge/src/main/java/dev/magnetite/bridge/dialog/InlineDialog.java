package dev.magnetite.bridge.dialog;

import com.google.gson.JsonObject;
import dev.magnetite.bridge.registry.EntryData;
import io.papermc.paper.dialog.Dialog;
import io.papermc.paper.registry.RegistryBuilderFactory;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.data.dialog.DialogBase;
import io.papermc.paper.registry.data.dialog.DialogRegistryEntry;
import io.papermc.paper.registry.data.dialog.type.DialogType;
import io.papermc.paper.registry.set.RegistrySet;
import io.papermc.paper.registry.set.RegistryValueSet;
import io.papermc.paper.registry.set.RegistryValueSetBuilder;
import io.papermc.paper.registry.tag.TagKey;
import java.util.ArrayList;
import java.util.List;
import java.util.Objects;
import java.util.function.Consumer;
import net.kyori.adventure.key.Key;
import org.bukkit.NamespacedKey;
import org.jspecify.annotations.Nullable;

/** A dialog defined in place outside the registry. */
@SuppressWarnings("removal")
public record InlineDialog(DialogBase base, DialogType type) implements Dialog, DialogRegistryEntry {

    /** Makes a dialog with the builder a plugin fills. */
    public static Dialog create(Consumer<RegistryBuilderFactory<Dialog, ? extends DialogRegistryEntry.Builder>> value) {
        return of(fill(value));
    }

    /** Wraps the fields of a dialog. */
    public static InlineDialog of(DialogRegistryEntry entry) {
        return new InlineDialog(entry.base(), entry.type());
    }

    /** A builder that starts with the fields of a dialog. */
    public static DialogRegistryEntry.Builder edit(DialogRegistryEntry entry) {
        return new Builder().base(entry.base()).type(entry.type());
    }

    /** The builder a plugin filled. */
    public static DialogRegistryEntry.Builder fill(
            Consumer<RegistryBuilderFactory<Dialog, ? extends DialogRegistryEntry.Builder>> value) {
        Factory factory = new Factory();
        value.accept(factory);
        Builder made = factory.builder;
        if (made == null) {
            throw new IllegalStateException("No dialog builder was asked for, call empty or copyFrom");
        }
        return made;
    }

    // A dialog outside the registry has no key of its own.
    @Override
    public NamespacedKey getKey() {
        throw new IllegalStateException("The inline dialog is not registered");
    }

    @Override
    public boolean is(TypedKey<Dialog> type) {
        return false;
    }

    @Override
    public boolean is(Key type) {
        return false;
    }

    @Override
    public boolean is(TagKey<Dialog> type) {
        return false;
    }

    // Hands out the builder an inline dialog is made from.
    private static final class Factory implements RegistryBuilderFactory<Dialog, DialogRegistryEntry.Builder> {

        private @Nullable Builder builder;

        @Override
        public DialogRegistryEntry.Builder empty() {
            return keep(new Builder());
        }

        private DialogRegistryEntry.Builder keep(Builder made) {
            builder = made;
            return made;
        }

        @Override
        public DialogRegistryEntry.Builder copyFrom(TypedKey<Dialog> key) {
            JsonObject data = EntryData.of("dialog", new NamespacedKey(key.key().namespace(), key.key().value()));
            if (data.isEmpty()) {
                throw new IllegalArgumentException("Key " + key + " does not exist");
            }
            return keep((Builder) edit(DialogReader.read(data)));
        }
    }

    // The base and type of an inline dialog while a plugin sets them.
    private static final class Builder implements DialogRegistryEntry.Builder {

        private @Nullable DialogBase base;
        private @Nullable DialogType type;

        @Override
        public RegistryValueSetBuilder<Dialog, DialogRegistryEntry.Builder> registryValueSet() {
            return new SetBuilder();
        }

        @Override
        public DialogBase base() {
            DialogBase known = base;
            if (known == null) {
                throw new IllegalStateException("A dialog needs a base");
            }
            return known;
        }

        @Override
        public DialogType type() {
            DialogType known = type;
            if (known == null) {
                throw new IllegalStateException("A dialog needs a type");
            }
            return known;
        }

        @Override
        public DialogRegistryEntry.Builder base(DialogBase dialogBase) {
            this.base = Objects.requireNonNull(dialogBase, "dialogBase");
            return this;
        }

        @Override
        public DialogRegistryEntry.Builder type(DialogType dialogType) {
            this.type = Objects.requireNonNull(dialogType, "dialogType");
            return this;
        }
    }

    // Collects inline dialogs for a dialog list.
    private static final class SetBuilder implements RegistryValueSetBuilder<Dialog, DialogRegistryEntry.Builder> {

        private final List<Dialog> made = new ArrayList<>();

        @Override
        public RegistryValueSetBuilder<Dialog, DialogRegistryEntry.Builder> add(
                Consumer<RegistryBuilderFactory<Dialog, ? extends DialogRegistryEntry.Builder>> builder) {
            made.add(create(builder));
            return this;
        }

        @Override
        public RegistryValueSet<Dialog> build() {
            return RegistrySet.valueSet(RegistryKey.DIALOG, made);
        }
    }
}
