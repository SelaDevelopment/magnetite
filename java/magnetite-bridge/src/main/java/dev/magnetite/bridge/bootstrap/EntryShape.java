package dev.magnetite.bridge.bootstrap;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import dev.magnetite.bridge.entity.MagnetiteDamageEffect;
import dev.magnetite.bridge.registry.EntryData;
import io.papermc.paper.registry.RegistryBuilder;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.data.BannerPatternRegistryEntry;
import io.papermc.paper.registry.data.CatSoundVariantRegistryEntry;
import io.papermc.paper.registry.data.CatTypeRegistryEntry;
import io.papermc.paper.registry.data.ChickenSoundVariantRegistryEntry;
import io.papermc.paper.registry.data.ChickenVariantRegistryEntry;
import io.papermc.paper.registry.data.CowSoundVariantRegistryEntry;
import io.papermc.paper.registry.data.CowVariantRegistryEntry;
import io.papermc.paper.registry.data.DamageTypeRegistryEntry;
import io.papermc.paper.registry.data.DecoratedPotPatternRegistryEntry;
import io.papermc.paper.registry.data.EnchantmentRegistryEntry;
import io.papermc.paper.registry.data.FrogVariantRegistryEntry;
import io.papermc.paper.registry.data.GameEventRegistryEntry;
import io.papermc.paper.registry.data.InstrumentRegistryEntry;
import io.papermc.paper.registry.data.JukeboxSongRegistryEntry;
import io.papermc.paper.registry.data.PaintingVariantRegistryEntry;
import io.papermc.paper.registry.data.PigSoundVariantRegistryEntry;
import io.papermc.paper.registry.data.PigVariantRegistryEntry;
import io.papermc.paper.registry.data.SulfurCubeArchetypeRegistryEntry;
import io.papermc.paper.registry.data.TimelineRegistryEntry;
import io.papermc.paper.registry.data.TrimMaterialRegistryEntry;
import io.papermc.paper.registry.data.TrimPatternRegistryEntry;
import io.papermc.paper.registry.data.WolfSoundVariantRegistryEntry;
import io.papermc.paper.registry.data.WolfVariantRegistryEntry;
import io.papermc.paper.registry.data.WorldClockRegistryEntry;
import io.papermc.paper.registry.data.ZombieNautilusVariantRegistryEntry;
import io.papermc.paper.registry.set.RegistrySet;
import io.papermc.paper.util.BoundChecker;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.OptionalInt;
import java.util.function.Consumer;
import org.bukkit.NamespacedKey;
import org.bukkit.damage.DamageScaling;
import org.bukkit.damage.DeathMessageType;
import org.jspecify.annotations.Nullable;

/** The fields of the entries of one registry. */
public record EntryShape(RegistryKey<?> registry, Class<? extends RegistryBuilder<?>> builder,
        Map<String, Field> fields) {

    /** One field with its place in the data file. A field that is not needed has a fallback. */
    public record Field(String name, String path, Conversion conversion, boolean needed, @Nullable Object fallback) {
    }

    private static final String ASSET = "clientTextureAsset";
    private static final String BABY_ASSET = "babyClientTextureAsset";
    private static final String ADULT = "adultSounds";
    private static final String BABY = "babySounds";

    /** Every registry plugins may extend in the order the server loads them. */
    static final List<EntryShape> ALL = List.of(
            of(RegistryKey.GAME_EVENT, GameEventRegistryEntry.Builder.class,
                    need("range", "notification_radius", Conversion.INT.checked(
                            v -> BoundChecker.requireNonNegative((Integer) v, "range")))),
            of(RegistryKey.TRIM_PATTERN, TrimPatternRegistryEntry.Builder.class,
                    need("assetId", "asset_id", Conversion.KEY),
                    need("description", "description", Conversion.COMPONENT),
                    may("decal", "decal", Conversion.FLAG, false)),
            of(RegistryKey.TRIM_MATERIAL, TrimMaterialRegistryEntry.Builder.class,
                    need("paletteId", "palette_id", Conversion.KEY),
                    need("description", "description", Conversion.COMPONENT)),
            of(RegistryKey.WOLF_VARIANT, WolfVariantRegistryEntry.Builder.class,
                    need("wildClientTextureAsset", "assets.wild", Conversion.ASSET),
                    need("tameClientTextureAsset", "assets.tame", Conversion.ASSET),
                    need("angryClientTextureAsset", "assets.angry", Conversion.ASSET),
                    need("babyWildClientTextureAsset", "baby_assets.wild", Conversion.ASSET),
                    need("babyTameClientTextureAsset", "baby_assets.tame", Conversion.ASSET),
                    need("babyAngryClientTextureAsset", "baby_assets.angry", Conversion.ASSET)),
            of(RegistryKey.PIG_VARIANT, PigVariantRegistryEntry.Builder.class,
                    need(ASSET, "asset_id", Conversion.ASSET), need(BABY_ASSET, "baby_asset_id", Conversion.ASSET),
                    may("model", "model", Conversion.names(PigVariantRegistryEntry.Model.class),
                            PigVariantRegistryEntry.Model.NORMAL)),
            of(RegistryKey.FROG_VARIANT, FrogVariantRegistryEntry.Builder.class,
                    need(ASSET, "asset_id", Conversion.ASSET)),
            of(RegistryKey.CAT_VARIANT, CatTypeRegistryEntry.Builder.class,
                    need(ASSET, "asset_id", Conversion.ASSET), need(BABY_ASSET, "baby_asset_id", Conversion.ASSET)),
            of(RegistryKey.COW_VARIANT, CowVariantRegistryEntry.Builder.class,
                    need(ASSET, "asset_id", Conversion.ASSET), need(BABY_ASSET, "baby_asset_id", Conversion.ASSET),
                    may("model", "model", Conversion.names(CowVariantRegistryEntry.Model.class),
                            CowVariantRegistryEntry.Model.NORMAL)),
            of(RegistryKey.CHICKEN_VARIANT, ChickenVariantRegistryEntry.Builder.class,
                    need(ASSET, "asset_id", Conversion.ASSET), need(BABY_ASSET, "baby_asset_id", Conversion.ASSET),
                    may("model", "model", Conversion.names(ChickenVariantRegistryEntry.Model.class),
                            ChickenVariantRegistryEntry.Model.NORMAL)),
            of(RegistryKey.WOLF_SOUND_VARIANT, WolfSoundVariantRegistryEntry.Builder.class,
                    need(ADULT, "adult_sounds", SoundSets.of(WolfSoundVariantRegistryEntry.SoundSet.class)),
                    need(BABY, "baby_sounds", SoundSets.of(WolfSoundVariantRegistryEntry.SoundSet.class))),
            of(RegistryKey.PIG_SOUND_VARIANT, PigSoundVariantRegistryEntry.Builder.class,
                    need(ADULT, "adult_sounds", SoundSets.of(PigSoundVariantRegistryEntry.SoundSet.class)),
                    need(BABY, "baby_sounds", SoundSets.of(PigSoundVariantRegistryEntry.SoundSet.class))),
            of(RegistryKey.CAT_SOUND_VARIANT, CatSoundVariantRegistryEntry.Builder.class,
                    need(ADULT, "adult_sounds", SoundSets.of(CatSoundVariantRegistryEntry.SoundSet.class)),
                    need(BABY, "baby_sounds", SoundSets.of(CatSoundVariantRegistryEntry.SoundSet.class))),
            of(RegistryKey.CHICKEN_SOUND_VARIANT, ChickenSoundVariantRegistryEntry.Builder.class,
                    need(ADULT, "adult_sounds", SoundSets.of(ChickenSoundVariantRegistryEntry.SoundSet.class)),
                    need(BABY, "baby_sounds", SoundSets.of(ChickenSoundVariantRegistryEntry.SoundSet.class))),
            of(RegistryKey.COW_SOUND_VARIANT, CowSoundVariantRegistryEntry.Builder.class,
                    need("ambientSound", "ambient_sound", Conversion.SOUND),
                    need("hurtSound", "hurt_sound", Conversion.SOUND),
                    need("deathSound", "death_sound", Conversion.SOUND),
                    need("stepSound", "step_sound", Conversion.SOUND)),
            of(RegistryKey.ZOMBIE_NAUTILUS_VARIANT, ZombieNautilusVariantRegistryEntry.Builder.class,
                    need(ASSET, "asset_id", Conversion.ASSET),
                    may("model", "model", Conversion.names(ZombieNautilusVariantRegistryEntry.Model.class),
                            ZombieNautilusVariantRegistryEntry.Model.NORMAL)),
            of(RegistryKey.PAINTING_VARIANT, PaintingVariantRegistryEntry.Builder.class,
                    need("width", "width", range("width", 1, 16)), need("height", "height", range("height", 1, 16)),
                    may("title", "title", Conversion.COMPONENT, null),
                    may("author", "author", Conversion.COMPONENT, null),
                    need("assetId", "asset_id", Conversion.KEY)),
            of(RegistryKey.DAMAGE_TYPE, DamageTypeRegistryEntry.Builder.class,
                    need("messageId", "message_id", Conversion.TEXT),
                    need("damageScaling", "scaling", Conversion.names(DamageScaling.class)),
                    need("exhaustion", "exhaustion", Conversion.FLOAT),
                    may("damageEffect", "effects", Conversion.EFFECT, MagnetiteDamageEffect.HURT),
                    may("deathMessageType", "death_message_type", Conversion.names(DeathMessageType.class),
                            DeathMessageType.DEFAULT)),
            of(RegistryKey.DECORATED_POT_PATTERN, DecoratedPotPatternRegistryEntry.Builder.class,
                    need("assetId", "asset_id", Conversion.KEY)),
            of(RegistryKey.BANNER_PATTERN, BannerPatternRegistryEntry.Builder.class,
                    need("assetId", "asset_id", Conversion.KEY),
                    need("translationKey", "translation_key", Conversion.TEXT)),
            of(RegistryKey.ENCHANTMENT, EnchantmentRegistryEntry.Builder.class,
                    need("supportedItems", "supported_items", Conversion.keys(RegistryKey.ITEM)),
                    may("primaryItems", "primary_items", Conversion.keys(RegistryKey.ITEM), null),
                    need("weight", "weight", range("weight", 1, 1024)),
                    need("maxLevel", "max_level", range("maxLevel", 1, 255)),
                    need("minimumCost", "min_cost", Conversion.COST),
                    need("maximumCost", "max_cost", Conversion.COST),
                    need("anvilCost", "anvil_cost", Conversion.INT.checked(
                            v -> BoundChecker.requireNonNegative((Integer) v, "anvilCost"))),
                    need("activeSlots", "slots", Conversion.SLOTS),
                    may("exclusiveWith", "exclusive_set", Conversion.keys(RegistryKey.ENCHANTMENT),
                            RegistrySet.keySet(RegistryKey.ENCHANTMENT)),
                    need("description", "description", Conversion.COMPONENT)),
            of(RegistryKey.JUKEBOX_SONG, JukeboxSongRegistryEntry.Builder.class,
                    need("soundEvent", "sound_event", Conversion.SOUND),
                    need("description", "description", Conversion.COMPONENT),
                    need("lengthInSeconds", "length_in_seconds", positive("lengthInSeconds")),
                    need("comparatorOutput", "comparator_output", range("comparatorOutput", 0, 15))),
            of(RegistryKey.INSTRUMENT, InstrumentRegistryEntry.Builder.class,
                    need("soundEvent", "sound_event", Conversion.SOUND),
                    need("duration", "use_duration", Conversion.FLOAT.checked(
                            v -> BoundChecker.requireNonNegative((Float) v, "duration"))),
                    need("range", "range", positive("range")),
                    may("durabilityDamage", "durability_damage", Conversion.INT.checked(
                            v -> BoundChecker.requireNonNegative((Integer) v, "durabilityDamage")), 0),
                    need("description", "description", Conversion.COMPONENT)),
            of(RegistryKey.SULFUR_CUBE_ARCHETYPE, SulfurCubeArchetypeRegistryEntry.Builder.class,
                    need("items", "items", Conversion.keys(RegistryKey.ITEM)),
                    may("attributeModifiers", "attribute_modifiers", Conversion.ATTRIBUTES, List.of()),
                    may("buoyant", "buoyant", Conversion.FLAG, false),
                    may("explosion", "explosion", Conversion.EXPLOSION, null),
                    may("contactDamage", "contact_damage", Conversion.CONTACT, null),
                    need("knockbackModifiers", "knockback_modifiers", Conversion.KNOCKBACK),
                    need("soundSettings", "sound_settings", Conversion.SOUND_SETTINGS)),
            of(RegistryKey.WORLD_CLOCK, WorldClockRegistryEntry.Builder.class),
            of(RegistryKey.TIMELINE, TimelineRegistryEntry.Builder.class,
                    need("clock", "clock", Conversion.entry(RegistryKey.WORLD_CLOCK)),
                    may("periodTicks", "period_ticks", new Conversion(
                            v -> Conversion.INT.write().apply(BoundChecker.requirePositive((Integer) v, "periodTicks")),
                            v -> OptionalInt.of(v.getAsInt())), OptionalInt.empty())));

    private static Conversion range(String name, int least, int most) {
        return Conversion.INT.checked(v -> BoundChecker.requireRange((Integer) v, name, least, most));
    }

    private static Conversion positive(String name) {
        return Conversion.FLOAT.checked(v -> BoundChecker.requirePositive((Float) v, name));
    }

    private static Field need(String name, String path, Conversion conversion) {
        return new Field(name, path, conversion, true, null);
    }

    private static Field may(String name, String path, Conversion conversion, @Nullable Object fallback) {
        return new Field(name, path, conversion, false, fallback);
    }

    private static EntryShape of(RegistryKey<?> registry, Class<? extends RegistryBuilder<?>> builder,
            Field... fields) {
        Map<String, Field> byName = new HashMap<>();
        for (Field field : fields) {
            byName.put(field.name(), field);
        }
        return new EntryShape(registry, builder, Map.copyOf(byName));
    }

    /** Reads a registered entry through the data the server has. */
    public static @Nullable Object view(RegistryKey<?> registry, NamespacedKey key) {
        EntryShape shape = find(registry);
        JsonObject data = shape == null ? new JsonObject() : EntryData.of(registry.key().value(), key);
        return data.isEmpty() ? null : view(registry, data);
    }

    /** Reads an entry through its data. */
    public static @Nullable Object view(RegistryKey<?> registry, JsonObject data) {
        EntryShape shape = find(registry);
        return shape == null ? null : new EntryBuilder(shape, data.deepCopy()).builder();
    }

    private static @Nullable EntryShape find(RegistryKey<?> registry) {
        for (EntryShape shape : ALL) {
            if (shape.registry().equals(registry)) {
                return shape;
            }
        }
        return null;
    }

    /** The data of an entry a plugin makes in place. */
    public static JsonObject make(RegistryKey<?> registry, Consumer<?> value) {
        EntryShape shape = Objects.requireNonNull(find(registry), "registry");
        EntryFactory factory = new EntryFactory(shape, key -> {
            JsonObject data = EntryData.of(registry.key().value(), new NamespacedKey(key.namespace(), key.value()));
            return data.isEmpty() ? null : data;
        });
        @SuppressWarnings("unchecked")
        Consumer<Object> fill = (Consumer<Object>) value;
        fill.accept(factory);
        JsonObject data = factory.finish();
        for (Field field : shape.fields().values()) {
            Object fallback = field.fallback();
            if (fallback != null && !data.has(field.path())) {
                data.add(field.path(), field.conversion().write().apply(fallback));
            }
        }
        return data;
    }

    /** The data of an entry nobody filled yet. Variants a plugin adds never spawn on their own. */
    JsonObject blank() {
        JsonObject out = new JsonObject();
        if (fields.containsKey(ASSET) || registry == RegistryKey.WOLF_VARIANT) {
            out.add("spawn_conditions", new JsonArray());
        }
        return out;
    }
}
