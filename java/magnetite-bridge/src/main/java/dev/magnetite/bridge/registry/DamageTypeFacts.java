package dev.magnetite.bridge.registry;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.MagnetiteDamageEffect;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import org.bukkit.NamespacedKey;
import org.bukkit.damage.DamageEffect;
import org.bukkit.damage.DamageScaling;
import org.bukkit.damage.DeathMessageType;
import org.jspecify.annotations.Nullable;

/** The data of a damage type that the host reads from the vanilla data. */
final class DamageTypeFacts {

    private static final int DAMAGE_TYPE = 13;
    private static final Map<NamespacedKey, DamageTypeFacts> CACHE = new ConcurrentHashMap<>();

    private final DamageEffect effect;
    private final DamageScaling scaling;
    private final DeathMessageType deathMessage;
    private final float exhaustion;

    private DamageTypeFacts(DamageEffect effect, DamageScaling scaling, DeathMessageType deathMessage,
            float exhaustion) {
        this.effect = effect;
        this.scaling = scaling;
        this.deathMessage = deathMessage;
        this.exhaustion = exhaustion;
    }

    private static @Nullable DamageTypeFacts of(NamespacedKey key) {
        DamageTypeFacts known = CACHE.get(key);
        if (known != null) {
            return known;
        }
        HostCall.Result r = HostCall.call(HostCall.SERVER, 0,
                new Wire.Writer().i32(DAMAGE_TYPE).text(key.toString()).toBytes());
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        if (in.i32() == 0) {
            return null;
        }
        MagnetiteDamageEffect effect = MagnetiteDamageEffect.byId(in.text());
        DamageScaling scaling = DamageScaling.valueOf(in.text().toUpperCase(Locale.ROOT));
        DeathMessageType message = DeathMessageType.valueOf(in.text().toUpperCase(Locale.ROOT));
        DamageTypeFacts facts = new DamageTypeFacts(effect == null ? MagnetiteDamageEffect.HURT : effect, scaling,
                message, (float) Double.longBitsToDouble(in.i64()));
        CACHE.put(key, facts);
        return facts;
    }

    /** Reads every damage type again. */
    static void forget() {
        CACHE.clear();
    }

    /** Answers a damage type getter. */
    static @Nullable Object answer(NamespacedKey key, String method) {
        DamageTypeFacts facts = switch (method) {
            case "getDamageEffect", "getDamageScaling", "getDeathMessageType", "getExhaustion" -> of(key);
            default -> null;
        };
        if (facts == null) {
            return null;
        }
        return switch (method) {
            case "getDamageEffect" -> facts.effect;
            case "getDamageScaling" -> facts.scaling;
            case "getDeathMessageType" -> facts.deathMessage;
            default -> facts.exhaustion;
        };
    }
}
