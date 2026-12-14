package dev.magnetite.bridge.entity;

import java.util.Collection;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import net.kyori.adventure.key.Key;
import org.bukkit.attribute.Attributable;
import org.bukkit.attribute.Attribute;
import org.bukkit.attribute.AttributeInstance;
import org.bukkit.attribute.AttributeModifier;
import org.jspecify.annotations.Nullable;

/** The default attributes of an entity type, which cannot be changed. */
public final class DefaultEntityAttributes implements Attributable {

    private final Map<String, EntityTypeFacts.Attribute> defaults;

    /** Wraps the defaults a type has. */
    public DefaultEntityAttributes(Map<String, EntityTypeFacts.Attribute> defaults) {
        this.defaults = defaults;
    }

    @Override
    public @Nullable AttributeInstance getAttribute(Attribute attribute) {
        EntityTypeFacts.Attribute found = defaults.get(attribute.getKey().toString());
        return found == null ? null : new Instance(attribute, found);
    }

    @Override
    public void registerAttribute(Attribute attribute) {
        throw new UnsupportedOperationException("Cannot register new attributes here");
    }

    /** One default attribute, readable only. */
    private record Instance(Attribute attribute, EntityTypeFacts.Attribute facts) implements AttributeInstance {

        private static UnsupportedOperationException readOnly() {
            return new UnsupportedOperationException("Cannot modify default attributes");
        }

        @Override
        public Attribute getAttribute() {
            return attribute;
        }

        @Override
        public double getBaseValue() {
            return facts.base();
        }

        @Override
        public void setBaseValue(double value) {
            throw readOnly();
        }

        @Override
        public Collection<AttributeModifier> getModifiers() {
            return List.of();
        }

        @Override
        public @Nullable AttributeModifier getModifier(Key key) {
            return null;
        }

        @Override
        public void removeModifier(Key key) {
            throw readOnly();
        }

        @Override
        @Deprecated(forRemoval = true, since = "1.21")
        @SuppressWarnings("removal")
        public @Nullable AttributeModifier getModifier(UUID uuid) {
            return null;
        }

        @Override
        @Deprecated(forRemoval = true, since = "1.21")
        @SuppressWarnings("removal")
        public void removeModifier(UUID uuid) {
            throw readOnly();
        }

        @Override
        public void addModifier(AttributeModifier modifier) {
            throw readOnly();
        }

        @Override
        public void addTransientModifier(AttributeModifier modifier) {
            throw readOnly();
        }

        @Override
        public void removeModifier(AttributeModifier modifier) {
            throw readOnly();
        }

        @Override
        public double getValue() {
            return facts.value();
        }

        @Override
        @Deprecated(since = "26.1")
        public double getDefaultValue() {
            return facts.base();
        }
    }
}
