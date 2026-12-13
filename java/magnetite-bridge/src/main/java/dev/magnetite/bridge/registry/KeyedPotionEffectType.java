package dev.magnetite.bridge.registry;

import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.tag.TagKey;
import java.util.Map;
import java.util.Set;
import net.kyori.adventure.key.Key;
import org.bukkit.Color;
import org.bukkit.NamespacedKey;
import org.bukkit.attribute.Attribute;
import org.bukkit.attribute.AttributeModifier;
import org.bukkit.potion.PotionEffect;
import org.bukkit.potion.PotionEffectType;
import org.bukkit.potion.PotionEffectTypeCategory;

/** Mob effect registry entry. Identity and creation work, the rest needs registry facts the ABI does not carry yet. */
@SuppressWarnings({"deprecation", "removal"})
final class KeyedPotionEffectType extends PotionEffectType {

    private static final Set<String> INSTANT = Set.of("instant_health", "instant_damage", "saturation");

    private final NamespacedKey key;
    private final int id;

    KeyedPotionEffectType(NamespacedKey key, int ordinal) {
        this.key = key;
        this.id = ordinal + 1;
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
        return INSTANT.contains(key.getKey());
    }

    @Override
    public PotionEffectTypeCategory getCategory() {
        throw Unimplemented.of("PotionEffectType.getCategory");
    }

    @Override
    public Color getColor() {
        throw Unimplemented.of("PotionEffectType.getColor");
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
        return KeyedProxy.enumName(key);
    }

    @Override
    public Map<Attribute, AttributeModifier> getEffectAttributes() {
        return Map.of();
    }

    @Override
    public double getAttributeModifierAmount(Attribute attribute, int effectAmplifier) {
        throw new IllegalArgumentException("Attribute " + attribute + " is not affected by " + key);
    }

    @Override
    public Category getEffectCategory() {
        throw Unimplemented.of("PotionEffectType.getEffectCategory");
    }

    @Override
    public String toString() {
        return "PotionEffectType[" + key + "]";
    }
}
