package dev.magnetite.bridge.bootstrap;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonPrimitive;
import dev.magnetite.bridge.entity.MagnetiteDamageEffect;
import dev.magnetite.bridge.registry.RegistryHolders;
import io.papermc.paper.registry.RegistryBuilderFactory;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.data.EnchantmentRegistryEntry.EnchantmentCost;
import io.papermc.paper.registry.data.RegistryBuilderProvider;
import io.papermc.paper.registry.data.SoundEventRegistryEntry;
import io.papermc.paper.registry.data.SulfurCubeArchetypeRegistryEntry.AttributeEntry;
import io.papermc.paper.registry.data.SulfurCubeArchetypeRegistryEntry.ContactDamage;
import io.papermc.paper.registry.data.SulfurCubeArchetypeRegistryEntry.ExplosionSettings;
import io.papermc.paper.registry.data.SulfurCubeArchetypeRegistryEntry.KnockbackModifiers;
import io.papermc.paper.registry.data.SulfurCubeArchetypeRegistryEntry.SoundSettings;
import io.papermc.paper.registry.data.client.ClientTextureAsset;
import io.papermc.paper.registry.holder.RegistryHolder;
import io.papermc.paper.registry.set.RegistryKeySet;
import io.papermc.paper.registry.set.RegistrySet;
import io.papermc.paper.registry.tag.Tag;
import io.papermc.paper.registry.tag.TagKey;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Objects;
import java.util.function.Consumer;
import java.util.function.Function;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.serializer.gson.GsonComponentSerializer;
import org.bukkit.Keyed;
import org.bukkit.NamespacedKey;
import org.bukkit.Sound;
import org.bukkit.attribute.AttributeModifier;
import org.bukkit.inventory.EquipmentSlotGroup;

/** Turns a value of the API into the JSON of a data file and back. */
public record Conversion(Function<Object, JsonElement> write, Function<JsonElement, Object> read) {

    static final Conversion INT = new Conversion(v -> new JsonPrimitive((Integer) v), JsonElement::getAsInt);
    static final Conversion FLOAT = new Conversion(v -> new JsonPrimitive((Float) v), JsonElement::getAsFloat);
    static final Conversion FLAG = new Conversion(v -> new JsonPrimitive((Boolean) v), JsonElement::getAsBoolean);
    static final Conversion TEXT = new Conversion(v -> new JsonPrimitive((String) v), JsonElement::getAsString);
    static final Conversion KEY = new Conversion(v -> name((Key) v), v -> Key.key(v.getAsString()));
    static final Conversion COMPONENT = new Conversion(
            v -> GsonComponentSerializer.gson().serializeToTree((Component) v),
            v -> GsonComponentSerializer.gson().deserializeFromTree(v));
    // The texture path follows from the id.
    static final Conversion ASSET = new Conversion(v -> name(((ClientTextureAsset) v).identifier()),
            v -> ClientTextureAsset.clientTextureAsset(Key.key(v.getAsString())));
    static final Conversion EFFECT = new Conversion(
            v -> new JsonPrimitive(((MagnetiteDamageEffect) v).name().toLowerCase(Locale.ROOT)),
            v -> Objects.requireNonNull(MagnetiteDamageEffect.byId(v.getAsString())));
    static final Conversion SOUND = new Conversion(Conversion::sound, Conversion::holder);
    static final Conversion COST = new Conversion(v -> {
        EnchantmentCost cost = (EnchantmentCost) v;
        JsonObject out = new JsonObject();
        out.addProperty("base", cost.baseCost());
        out.addProperty("per_level_above_first", cost.additionalPerLevelCost());
        return out;
    }, v -> EnchantmentCost.of(at(v, "base").getAsInt(), at(v, "per_level_above_first").getAsInt()));
    static final Conversion SLOTS = new Conversion(v -> {
        JsonArray out = new JsonArray();
        ((Iterable<?>) v).forEach(slot -> out.add(slot.toString()));
        return out;
    }, v -> list(v, slot -> Objects.requireNonNull(EquipmentSlotGroup.getByName(slot.getAsString()))));
    static final Conversion ATTRIBUTES = new Conversion(v -> {
        JsonArray out = new JsonArray();
        ((Iterable<?>) v).forEach(entry -> out.add(attribute((AttributeEntry) entry)));
        return out;
    }, v -> list(v, Conversion::attribute));
    static final Conversion EXPLOSION = new Conversion(v -> {
        ExplosionSettings settings = (ExplosionSettings) v;
        JsonObject out = new JsonObject();
        out.addProperty("power", settings.power());
        out.addProperty("causes_fire", settings.incendiary());
        out.addProperty("fuse", settings.fuseTicks());
        return out;
    }, v -> ExplosionSettings.of(at(v, "power").getAsInt(), at(v, "causes_fire").getAsBoolean(),
            at(v, "fuse").getAsInt()));
    static final Conversion CONTACT = new Conversion(v -> {
        ContactDamage contact = (ContactDamage) v;
        JsonObject out = new JsonObject();
        out.add("damage_type", name(contact.damageType().key()));
        out.addProperty("amount", contact.amount());
        out.addProperty("attribute_to_source", contact.attributeToSource());
        return out;
    }, v -> ContactDamage.of(TypedKey.create(RegistryKey.DAMAGE_TYPE, at(v, "damage_type").getAsString()),
            at(v, "amount").getAsFloat(), at(v, "attribute_to_source").getAsBoolean()));
    static final Conversion KNOCKBACK = new Conversion(v -> {
        KnockbackModifiers modifiers = (KnockbackModifiers) v;
        JsonObject out = new JsonObject();
        out.addProperty("horizontal_power", modifiers.horizontalPower());
        out.addProperty("vertical_power", modifiers.verticalPower());
        return out;
    }, v -> KnockbackModifiers.of(at(v, "horizontal_power").getAsFloat(), at(v, "vertical_power").getAsFloat()));
    static final Conversion SOUND_SETTINGS = new Conversion(v -> {
        SoundSettings settings = (SoundSettings) v;
        JsonObject out = new JsonObject();
        out.add("hit_sound", sound(settings.hitSound()));
        out.add("push_sound", sound(settings.pushSound()));
        out.addProperty("push_sound_impulse_threshold", settings.pushSoundImpulseThreshold());
        out.addProperty("push_sound_cooldown", settings.pushSoundCooldown());
        return out;
    }, v -> SoundSettings.of(holder(at(v, "hit_sound")), holder(at(v, "push_sound")),
            at(v, "push_sound_impulse_threshold").getAsFloat(), at(v, "push_sound_cooldown").getAsFloat()));

    /** A conversion that checks a number before it is written. */
    Conversion checked(Consumer<Object> check) {
        return new Conversion(v -> {
            check.accept(v);
            return write.apply(v);
        }, read);
    }

    /** The lower case names of an enum. */
    static <E extends Enum<E>> Conversion names(Class<E> type) {
        return new Conversion(v -> new JsonPrimitive(((Enum<?>) v).name().toLowerCase(Locale.ROOT)),
                v -> Enum.valueOf(type, v.getAsString().toUpperCase(Locale.ROOT)));
    }

    /** The key of an entry of another registry. */
    static <T> Conversion entry(RegistryKey<T> registry) {
        return new Conversion(v -> name(((TypedKey<?>) v).key()),
                v -> TypedKey.create(registry, v.getAsString()));
    }

    /** A tag or a list of entries. */
    static <T extends Keyed> Conversion keys(RegistryKey<T> registry) {
        return new Conversion(Conversion::keys, v -> {
            if (v.isJsonPrimitive() && v.getAsString().startsWith("#")) {
                return new EventTag<>(TagKey.create(registry, v.getAsString().substring(1)));
            }
            List<TypedKey<T>> keys = new ArrayList<>();
            for (JsonElement key : v.isJsonArray() ? v.getAsJsonArray().asList() : List.of(v)) {
                keys.add(TypedKey.create(registry, key.getAsString()));
            }
            return RegistrySet.keySet(registry, keys);
        });
    }

    private static JsonElement keys(Object set) {
        if (set instanceof Tag<?> tag) {
            return new JsonPrimitive("#" + tag.tagKey().key().asString());
        }
        JsonArray out = new JsonArray();
        for (TypedKey<?> key : ((RegistryKeySet<?>) set).values()) {
            out.add(key.key().asString());
        }
        return out;
    }

    private static JsonPrimitive name(Key key) {
        return new JsonPrimitive(key.asString());
    }

    private static JsonElement at(JsonElement object, String name) {
        return object.getAsJsonObject().get(name);
    }

    private static List<Object> list(JsonElement values, Function<JsonElement, Object> read) {
        List<Object> out = new ArrayList<>();
        values.getAsJsonArray().forEach(v -> out.add(read.apply(v)));
        return List.copyOf(out);
    }

    /** Writes a sound in any form the builders take. */
    @SuppressWarnings("unchecked")
    static JsonElement sound(Object value) {
        return switch (value) {
            case TypedKey<?> key -> name(key.key());
            case RegistryHolder.Reference<?, ?> holder -> name(holder.key().key());
            case RegistryHolder<?, ?> holder -> sound((SoundEventRegistryEntry) holder.entry());
            case Consumer<?> made -> {
                Sound sound = RegistryBuilderProvider.instance().create(RegistryKey.SOUND_EVENT,
                        (Consumer<RegistryBuilderFactory<Sound, ? extends SoundEventRegistryEntry.Builder>>) made);
                yield sound(RegistryHolders.inlined(RegistryKey.SOUND_EVENT, sound));
            }
            default -> throw new IllegalArgumentException("Not a sound: " + value);
        };
    }

    private static JsonObject sound(SoundEventRegistryEntry entry) {
        JsonObject out = new JsonObject();
        out.add("sound_id", name(entry.location()));
        Float range = entry.fixedRange();
        if (range != null) {
            out.addProperty("range", range);
        }
        return out;
    }

    /** Reads a sound given by key or in place. */
    static RegistryHolder<Sound, SoundEventRegistryEntry> holder(JsonElement value) {
        if (value.isJsonPrimitive()) {
            return RegistryHolders.reference(TypedKey.create(RegistryKey.SOUND_EVENT, value.getAsString()));
        }
        JsonElement range = at(value, "range");
        Sound sound = RegistryBuilderProvider.instance().create(RegistryKey.SOUND_EVENT, made -> made.empty()
                .location(Key.key(at(value, "sound_id").getAsString()))
                .fixedRange(range == null ? null : range.getAsFloat()));
        return RegistryHolders.inlined(RegistryKey.SOUND_EVENT, sound);
    }

    private static JsonObject attribute(AttributeEntry entry) {
        AttributeModifier modifier = entry.modifier();
        JsonObject out = new JsonObject();
        out.add("attribute", name(entry.attribute().key()));
        out.addProperty("id", modifier.getKey().toString());
        out.addProperty("amount", modifier.getAmount());
        out.addProperty("operation", switch (modifier.getOperation()) {
            case ADD_NUMBER -> "add_value";
            case ADD_SCALAR -> "add_multiplied_base";
            case MULTIPLY_SCALAR_1 -> "add_multiplied_total";
        });
        return out;
    }

    private static AttributeEntry attribute(JsonElement value) {
        AttributeModifier.Operation operation = switch (at(value, "operation").getAsString()) {
            case "add_multiplied_base" -> AttributeModifier.Operation.ADD_SCALAR;
            case "add_multiplied_total" -> AttributeModifier.Operation.MULTIPLY_SCALAR_1;
            default -> AttributeModifier.Operation.ADD_NUMBER;
        };
        NamespacedKey id = Objects.requireNonNull(NamespacedKey.fromString(at(value, "id").getAsString()));
        return AttributeEntry.of(TypedKey.create(RegistryKey.ATTRIBUTE, at(value, "attribute").getAsString()),
                new AttributeModifier(id, at(value, "amount").getAsDouble(), operation, EquipmentSlotGroup.ANY));
    }
}
