package dev.magnetite.bridge.registry;

import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import io.papermc.paper.registry.RegistryAccess;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.tag.TagKey;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.TranslatableComponent;
import org.bukkit.GameEvent;
import org.bukkit.MusicInstrument;
import org.bukkit.NamespacedKey;
import org.bukkit.Sound;
import org.bukkit.generator.structure.Structure;
import org.bukkit.generator.structure.StructureType;

/** Small registry entries for abstract API classes. */
final class KeyedSimpleEntries {

    private KeyedSimpleEntries() {
    }

    /** Game event entry. */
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
            return EntryData.of("game_event", key).get("range").getAsInt();
        }

        @Override
        public int getVibrationLevel() {
            JsonElement frequency = EntryData.of("game_event", key).get("frequency");
            return frequency == null ? 0 : frequency.getAsInt();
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

    /** Goat horn instrument entry. */
    @SuppressWarnings({"deprecation", "removal"})
    static final class KeyedMusicInstrument extends MusicInstrument {

        private final NamespacedKey key;

        KeyedMusicInstrument(NamespacedKey key) {
            this.key = key;
        }

        private JsonObject data() {
            return EntryData.of("instrument", key);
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
            return data().get("use_duration").getAsFloat();
        }

        @Override
        public float getRange() {
            return data().get("range").getAsFloat();
        }

        @Override
        public Component description() {
            Component text = ProxyFacts.text(data(), "description");
            return text != null ? text
                    : Component.translatable("instrument." + key.getNamespace() + "." + key.getKey());
        }

        @Override
        public Sound getSound() {
            return ProxyFacts.sound(data().get("sound_event"));
        }

        @Override
        public String translationKey() {
            return description() instanceof TranslatableComponent text ? text.key()
                    : "instrument." + key.getNamespace() + "." + key.getKey();
        }

        @Override
        public String toString() {
            return "MusicInstrument[" + key + "]";
        }
    }
}
