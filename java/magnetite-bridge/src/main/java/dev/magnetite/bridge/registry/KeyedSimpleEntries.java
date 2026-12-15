package dev.magnetite.bridge.registry;

import com.google.gson.JsonElement;
import io.papermc.paper.registry.RegistryAccess;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.tag.TagKey;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import org.bukkit.GameEvent;
import org.bukkit.MusicInstrument;
import org.bukkit.NamespacedKey;
import org.bukkit.Sound;
import org.bukkit.generator.structure.Structure;
import org.bukkit.generator.structure.StructureType;

/** Small registry entries for abstract API classes that carry only a key. */
final class KeyedSimpleEntries {

    private KeyedSimpleEntries() {
    }

    /** Game event entry. Range and vibration level need registry facts the ABI does not carry yet. */
    static final class KeyedGameEvent extends GameEvent {

        private final NamespacedKey key;

        KeyedGameEvent(NamespacedKey key) {
            this.key = key;
        }

        @Override
        public NamespacedKey getKey() {
            return key;
        }

        @Override
        public boolean is(TypedKey<GameEvent> type) {
            return RegistryElements.is(this, type);
        }

        @Override
        public boolean is(Key type) {
            return RegistryElements.is(this, type);
        }

        @Override
        public boolean is(TagKey<GameEvent> type) {
            return RegistryElements.is(this, type);
        }

        @Override
        public int getRange() {
            throw Unimplemented.of("GameEvent.getRange");
        }

        @Override
        public int getVibrationLevel() {
            throw Unimplemented.of("GameEvent.getVibrationLevel");
        }

        @Override
        public String toString() {
            return "GameEvent[" + key + "]";
        }
    }

    /** Structure type entry. */
    static final class KeyedStructureType extends StructureType {

        private final NamespacedKey key;

        KeyedStructureType(NamespacedKey key) {
            this.key = key;
        }

        @Override
        public NamespacedKey getKey() {
            return key;
        }

        @Override
        public boolean is(TypedKey<StructureType> type) {
            return RegistryElements.is(this, type);
        }

        @Override
        public boolean is(Key type) {
            return RegistryElements.is(this, type);
        }

        @Override
        public boolean is(TagKey<StructureType> type) {
            return RegistryElements.is(this, type);
        }

        @Override
        public String toString() {
            return "StructureType[" + key + "]";
        }
    }

    /** Structure entry. */
    @SuppressWarnings({"deprecation", "removal"})
    static final class KeyedStructure extends Structure {

        private final NamespacedKey key;

        KeyedStructure(NamespacedKey key) {
            this.key = key;
        }

        @Override
        public NamespacedKey getKey() {
            return key;
        }

        @Override
        public boolean is(TypedKey<Structure> type) {
            return RegistryElements.is(this, type);
        }

        @Override
        public boolean is(Key type) {
            return RegistryElements.is(this, type);
        }

        @Override
        public boolean is(TagKey<Structure> type) {
            return RegistryElements.is(this, type);
        }

        @Override
        public StructureType getStructureType() {
            JsonElement type = EntryData.of("worldgen/structure", key).get("type");
            StructureType found = type == null ? null : RegistryAccess.registryAccess()
                    .getRegistry(RegistryKey.STRUCTURE_TYPE).get(NamespacedKey.fromString(type.getAsString()));
            if (found == null) {
                throw new IllegalStateException("The structure " + key + " has no known type");
            }
            return found;
        }

        @Override
        public String toString() {
            return "Structure[" + key + "]";
        }
    }

    /** Goat horn instrument entry. Its sound and timing need registry facts the ABI does not carry yet. */
    @SuppressWarnings({"deprecation", "removal"})
    static final class KeyedMusicInstrument extends MusicInstrument {

        private final NamespacedKey key;

        KeyedMusicInstrument(NamespacedKey key) {
            this.key = key;
        }

        @Override
        public NamespacedKey getKey() {
            return key;
        }

        @Override
        public boolean is(TypedKey<MusicInstrument> type) {
            return RegistryElements.is(this, type);
        }

        @Override
        public boolean is(Key type) {
            return RegistryElements.is(this, type);
        }

        @Override
        public boolean is(TagKey<MusicInstrument> type) {
            return RegistryElements.is(this, type);
        }

        @Override
        public float getDuration() {
            throw Unimplemented.of("MusicInstrument.getDuration");
        }

        @Override
        public float getRange() {
            throw Unimplemented.of("MusicInstrument.getRange");
        }

        @Override
        public Component description() {
            return Component.translatable(translationKey());
        }

        @Override
        public Sound getSound() {
            throw Unimplemented.of("MusicInstrument.getSound");
        }

        @Override
        public String translationKey() {
            return "instrument." + key.getNamespace() + "." + key.getKey();
        }

        @Override
        public String toString() {
            return "MusicInstrument[" + key + "]";
        }
    }
}
