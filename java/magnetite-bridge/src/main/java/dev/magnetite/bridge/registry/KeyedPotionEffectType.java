package dev.magnetite.bridge.registry;

import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.tag.TagKey;
import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Objects;
import net.kyori.adventure.key.Key;
import org.bukkit.Color;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.attribute.Attribute;
import org.bukkit.attribute.AttributeModifier;
import org.bukkit.inventory.EquipmentSlotGroup;
import org.bukkit.potion.PotionEffect;
import org.bukkit.potion.PotionEffectType;
import org.bukkit.potion.PotionEffectTypeCategory;

/** Mob effect registry entry. Identity and creation work. */
@SuppressWarnings({"deprecation", "removal"})
final class KeyedPotionEffectType extends PotionEffectType {

    private static final Map<String, String> LEGACY_NAMES = Map.of("slowness", "SLOW", "haste", "FAST_DIGGING",
            "mining_fatigue", "SLOW_DIGGING", "strength", "INCREASE_DAMAGE", "instant_health", "HEAL",
            "instant_damage", "HARM", "jump_boost", "JUMP", "nausea", "CONFUSION", "resistance",
            "DAMAGE_RESISTANCE");

    private final NamespacedKey key;
    private final int id;

    KeyedPotionEffectType(NamespacedKey key, int ordinal) {
        this.key = key;
        this.id = ordinal + 1;
    }

    private JsonObject data() {
        return EntryData.of("mob_effect", key);
    }

    private List<JsonObject> modifiers() {
        List<JsonObject> out = new ArrayList<>();
        JsonElement list = data().get("modifiers");
        if (list != null) {
            for (JsonElement modifier : list.getAsJsonArray()) {
                out.add(modifier.getAsJsonObject());
            }
        }
        return out;
    }

    private static NamespacedKey name(JsonObject modifier, String field) {
        return Objects.requireNonNull(NamespacedKey.fromString(modifier.get(field).getAsString()));
    }

    private static AttributeModifier.Operation operation(String vanilla) {
        return switch (vanilla) {
            case "ADD_MULTIPLIED_BASE" -> AttributeModifier.Operation.ADD_SCALAR;
            case "ADD_MULTIPLIED_TOTAL" -> AttributeModifier.Operation.MULTIPLY_SCALAR_1;
            default -> AttributeModifier.Operation.ADD_NUMBER;
        };
    }

    @Override
    public NamespacedKey getKey() {
        return key;
    }

    @Override
    public boolean is(TypedKey<PotionEffectType> type) {
        return RegistryElements.is(this, type);
    }

    @Override
    public boolean is(Key type) {
        return RegistryElements.is(this, type);
    }

    @Override
    public boolean is(TagKey<PotionEffectType> type) {
        return RegistryElements.is(this, type);
    }

    @Override
    public String translationKey() {
        return "effect." + key.getNamespace() + "." + key.getKey();
    }

    @Override
    public String getTranslationKey() {
        return translationKey();
    }

    @Override
    public PotionEffect createEffect(int duration, int amplifier) {
        return new PotionEffect(this, isInstant() ? 1 : duration, amplifier);
    }

    @Override
    public boolean isInstant() {
        JsonElement instant = data().get("instant");
        return instant != null && instant.getAsBoolean();
    }

    @Override
    public PotionEffectTypeCategory getCategory() {
        return PotionEffectTypeCategory.valueOf(data().get("category").getAsString());
    }

    @Override
    public Color getColor() {
        return Color.fromRGB(data().get("color").getAsInt() & 0xFFFFFF);
    }

    @Override
    public double getDurationModifier() {
        return 1.0;
    }

    @Override
    public int getId() {
        return id;
    }

    @Override
    public String getName() {
        // Effects newer than darkness never had a constant name.
        if (id > 33 || !key.getNamespace().equals(NamespacedKey.MINECRAFT)) {
            return key.toString();
        }
        return LEGACY_NAMES.getOrDefault(key.getKey(), key.getKey().toUpperCase(Locale.ROOT));
    }

    @Override
    public Map<Attribute, AttributeModifier> getEffectAttributes() {
        Map<Attribute, AttributeModifier> out = new LinkedHashMap<>();
        for (JsonObject modifier : modifiers()) {
            Attribute attribute = Registry.ATTRIBUTE.get(name(modifier, "attribute"));
            if (attribute != null) {
                out.put(attribute, new AttributeModifier(name(modifier, "id"), modifier.get("amount").getAsDouble(),
                        operation(modifier.get("operation").getAsString()), EquipmentSlotGroup.ANY));
            }
        }
        return Collections.unmodifiableMap(out);
    }

    @Override
    public double getAttributeModifierAmount(Attribute attribute, int effectAmplifier) {
        if (effectAmplifier < 0) {
            throw new IllegalArgumentException("effectAmplifier must be greater than or equal to 0");
        }
        for (JsonObject modifier : modifiers()) {
            if (name(modifier, "attribute").equals(attribute.getKey())) {
                return modifier.get("amount").getAsDouble() * (effectAmplifier + 1);
            }
        }
        throw new IllegalArgumentException(attribute + " is not present on " + key);
    }

    @Override
    public Category getEffectCategory() {
        return Category.valueOf(data().get("category").getAsString());
    }

    @Override
    public String toString() {
        return "PotionEffectType[" + key + "]";
    }
}
