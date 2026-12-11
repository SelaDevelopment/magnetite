package io.papermc.paper.datacomponent.item.consumable;

import com.google.common.base.Preconditions;
import io.papermc.paper.registry.set.RegistryKeySet;
import java.util.List;
import java.util.Objects;
import net.kyori.adventure.key.Key;
import org.bukkit.potion.PotionEffect;
import org.bukkit.potion.PotionEffectType;

/** Paper consume effect service. */
public final class MagnetiteConsumableTypes implements ConsumableTypesBridge {

    /** Creates the service. Called by the service loader. */
    public MagnetiteConsumableTypes() {
    }

    record ApplyEffects(List<PotionEffect> effects, float probability) implements ConsumeEffect.ApplyStatusEffects {
    }

    record RemoveEffects(RegistryKeySet<PotionEffectType> removeEffects) implements ConsumeEffect.RemoveStatusEffects {
    }

    record ClearEffects() implements ConsumeEffect.ClearAllStatusEffects {
    }

    record Sound(Key sound) implements ConsumeEffect.PlaySound {
    }

    record Teleport(float diameter, boolean directionalParticles) implements ConsumeEffect.TeleportRandomly {
    }

    private static final ClearEffects CLEAR = new ClearEffects();

    @Override
    public ConsumeEffect.ApplyStatusEffects applyStatusEffects(List<PotionEffect> effectList, float probability) {
        Preconditions.checkArgument(probability >= 0 && probability <= 1, "probability must be between 0 and 1");
        return new ApplyEffects(List.copyOf(effectList), probability);
    }

    @Override
    public ConsumeEffect.RemoveStatusEffects removeStatusEffects(RegistryKeySet<PotionEffectType> effectTypes) {
        return new RemoveEffects(Objects.requireNonNull(effectTypes, "effectTypes"));
    }

    @Override
    public ConsumeEffect.ClearAllStatusEffects clearAllStatusEffects() {
        return CLEAR;
    }

    @Override
    public ConsumeEffect.PlaySound playSoundEffect(Key sound) {
        return new Sound(Objects.requireNonNull(sound, "sound"));
    }

    @Override
    public ConsumeEffect.TeleportRandomly teleportRandomlyEffect(float diameter, boolean directionalParticles) {
        Preconditions.checkArgument(diameter > 0, "diameter must be positive");
        return new Teleport(diameter, directionalParticles);
    }
}
