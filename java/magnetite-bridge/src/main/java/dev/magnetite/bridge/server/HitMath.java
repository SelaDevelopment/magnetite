package dev.magnetite.bridge.server;

import com.google.common.base.Function;
import dev.magnetite.bridge.Wire;
import java.util.EnumMap;
import java.util.Map;
import org.bukkit.event.entity.EntityDamageEvent;
import org.bukkit.event.entity.EntityDamageEvent.DamageModifier;

/** The damage of a hit and what stands between it and the health of the victim. */
@SuppressWarnings({"deprecation", "removal"})
record HitMath(double raw, boolean critical, int flags, int resistance, float last, float freezing,
        float helmet, float armor, float toughness, float scale, float shift, float protection,
        float magic, float absorption, float[] shares) {
    private static final DamageModifier[] PARTS = DamageModifier.values();
    private static final int LIVING = 1;
    private static final int GUARDED = 2;
    private static final int FREEZES = 4;
    private static final int HITS_HELMET = 8;
    private static final int PLAYER = 16;
    private static final int ARMORED = 32;

    /** The values of an event and how each one follows from the damage before it. */
    record Parts(Map<DamageModifier, Double> values,
            Map<DamageModifier, Function<? super Double, Double>> rules) {
    }

    static HitMath read(Wire.Reader in) {
        double raw = number(in);
        boolean critical = in.i32() != 0;
        int flags = in.i32();
        if (flags == 0) {
            return new HitMath(raw, critical, 0, 0, 0, 1, 1, 0, 0, 1, 0, 0, 1, 0, new float[0]);
        }
        int resistance = in.i32();
        float[] f = new float[10];
        for (int i = 0; i < f.length; i++) {
            f[i] = (float) number(in);
        }
        float[] shares = new float[2 * in.i32()];
        for (int i = 0; i < shares.length; i++) {
            shares[i] = (float) number(in);
        }
        return new HitMath(raw, critical, flags, resistance, f[0], f[1], f[2], f[3], f[4], f[5], f[6],
                f[7], f[8], f[9], shares);
    }

    private static double number(Wire.Reader in) {
        return Double.longBitsToDouble(in.i64());
    }

    private boolean has(int flag) {
        return (flags & flag) != 0;
    }

    Parts parts() {
        Map<DamageModifier, Double> values = new EnumMap<>(DamageModifier.class);
        Map<DamageModifier, Function<? super Double, Double>> rules = new EnumMap<>(DamageModifier.class);
        values.put(DamageModifier.BASE, raw);
        rules.put(DamageModifier.BASE, d -> -0.0);
        if (!has(LIVING)) {
            return new Parts(values, rules);
        }
        double left = raw;
        for (DamageModifier part : PARTS) {
            if (part == DamageModifier.BASE) {
                continue;
            }
            Function<? super Double, Double> rule = rule(part);
            double value = rule.apply(left);
            left += value;
            if (applies(part)) {
                values.put(part, value);
                rules.put(part, rule);
            }
        }
        return new Parts(values, rules);
    }

    private boolean applies(DamageModifier part) {
        return switch (part) {
            case FREEZING -> has(FREEZES);
            case HARD_HAT -> has(HITS_HELMET);
            case BLOCKING -> has(PLAYER);
            default -> true;
        };
    }

    private Function<? super Double, Double> rule(DamageModifier part) {
        return switch (part) {
            case BASE -> d -> -0.0;
            case INVULNERABILITY_REDUCTION -> d ->
                    !has(GUARDED) || last == 0 || d.floatValue() < last ? 0.0 : (double) -last;
            case FREEZING -> d -> -(d - d * freezing);
            case HARD_HAT -> d -> -(d - d * helmet);
            case BLOCKING -> d -> (double) -blocked(d.floatValue());
            case ARMOR -> d -> -(d - pastArmor(d.floatValue()));
            case RESISTANCE -> d -> -(d - pastResistance(d.floatValue()));
            case MAGIC -> d -> -(d - pastMagic(d.floatValue()));
            case ABSORPTION -> d -> -Math.max(d - Math.max(d - absorption, 0.0), 0.0);
        };
    }

    private float blocked(float damage) {
        float most = Math.max(damage, 0);
        float taken = 0;
        for (int i = 0; i < shares.length; i += 2) {
            taken += Math.min(Math.max(shares[i] + shares[i + 1] * most, 0), most);
        }
        return Math.min(taken, most);
    }

    private float pastArmor(float damage) {
        if (!has(ARMORED)) {
            return damage;
        }
        float real = Math.min(Math.max(armor - damage / (2 + toughness / 4), armor * 0.2f), 20);
        return damage * (1 - Math.clamp(real / 25 * scale + shift, 0f, 1f));
    }

    private float pastResistance(float damage) {
        return resistance <= 0 ? damage : Math.max(damage * (25 - resistance * 5) / 25, 0);
    }

    private float pastMagic(float damage) {
        return damage <= 0 ? damage : damage * (1 - Math.clamp(protection, 0f, 20f) / 25) * magic;
    }

    /** Writes the answer of a listened hit. */
    static byte[] answer(EntityDamageEvent event, byte flag) {
        Wire.Writer out = new Wire.Writer().raw(new byte[] {flag});
        for (DamageModifier part : PARTS) {
            double value = event.isApplicable(part) ? event.getDamage(part) : 0;
            out.i64(Double.doubleToLongBits(value));
        }
        return out.toBytes();
    }
}
