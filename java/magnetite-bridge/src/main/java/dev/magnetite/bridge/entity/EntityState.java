package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import java.util.ArrayList;
import java.util.Collection;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Set;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.attribute.Attribute;
import org.bukkit.attribute.AttributeInstance;
import org.bukkit.damage.DamageSource;
import org.bukkit.entity.Entity;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Player;
import org.bukkit.event.entity.EntityDamageEvent.DamageCause;
import org.bukkit.potion.PotionEffect;
import org.bukkit.potion.PotionEffectType;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** Effects, attributes, damage, velocity and tags. */
public final class EntityState {

    static final int EFFECTS = 0;
    static final int EFFECT_ADD = 1;
    static final int EFFECT_REMOVE = 2;
    static final int ATTRIBUTE = 3;
    static final int ATTRIBUTE_BASE = 4;
    static final int MODIFIER_ADD = 5;
    static final int MODIFIER_REMOVE = 6;
    static final int DAMAGE = 7;
    static final int VELOCITY = 8;
    static final int TAGS = 9;
    static final int TAG_ADD = 10;
    static final int TAG_REMOVE = 11;
    static final int VELOCITY_GET = 12;
    static final int MOVEMENT = 13;

    private static final int AMBIENT = 1;
    private static final int PARTICLES = 2;
    private static final int ICON = 4;

    private EntityState() {
    }

    static Wire.Writer request(int id, int op) {
        return new Wire.Writer().i32(id).i32(op);
    }

    static HostCall.Result call(Wire.Writer w) {
        return HostCall.call(HostCall.ENTITY, 0, w.toBytes());
    }

    private static HostCall.Result ask(Wire.Writer w) {
        return HostCall.ask(HostCall.ENTITY, 0, w.toBytes());
    }

    static Wire.Writer dbl(Wire.Writer w, double v) {
        return w.i64(Double.doubleToLongBits(v));
    }

    static double dbl(Wire.Reader r) {
        return Double.longBitsToDouble(r.i64());
    }

    // Effects

    /** Decodes an effect list the way the entity host call writes it. */
    public static List<PotionEffect> readEffects(Wire.Reader in) {
        int n = in.i32();
        List<PotionEffect> out = new ArrayList<>(n);
        for (int i = 0; i < n; i++) {
            NamespacedKey key = NamespacedKey.fromString(in.text());
            int amplifier = in.i32();
            int duration = in.i32();
            int flags = in.i32();
            PotionEffectType type = key == null ? null : Registry.EFFECT.get(key);
            if (type != null) {
                out.add(new PotionEffect(type, duration, amplifier, (flags & AMBIENT) != 0,
                        (flags & PARTICLES) != 0, (flags & ICON) != 0));
            }
        }
        return out;
    }

    /** Encodes one effect for the add call. */
    public static Wire.Writer writeEffect(Wire.Writer w, PotionEffect effect) {
        int flags = (effect.isAmbient() ? AMBIENT : 0) | (effect.hasParticles() ? PARTICLES : 0)
                | (effect.hasIcon() ? ICON : 0);
        return w.text(effect.getType().getKey().toString()).i32(effect.getAmplifier())
                .i32(effect.getDuration()).i32(flags);
    }

    /** Lists the running effects. */
    public static List<PotionEffect> effects(int id) {
        HostCall.Result r = ask(request(id, EFFECTS));
        return r.ok() ? readEffects(r.reader()) : new ArrayList<>();
    }

    /** Finds one running effect. */
    public static @Nullable PotionEffect effect(int id, PotionEffectType type) {
        for (PotionEffect e : effects(id)) {
            if (e.getType().equals(type)) {
                return e;
            }
        }
        return null;
    }

    /** Adds an effect. Returns false when it changed nothing. */
    public static boolean addEffect(int id, PotionEffect effect) {
        HostCall.Result r = call(writeEffect(request(id, EFFECT_ADD), effect));
        return r.ok() && r.reader().i32() != 0;
    }

    /** Adds several effects. Returns false when one of them changed nothing. */
    public static boolean addEffects(int id, Collection<PotionEffect> effects) {
        boolean all = true;
        for (PotionEffect e : effects) {
            all &= addEffect(id, e);
        }
        return all;
    }

    /** Removes an effect. */
    public static void removeEffect(int id, @Nullable PotionEffectType type) {
        call(request(id, EFFECT_REMOVE).text(type == null ? "" : type.getKey().toString()));
    }

    /** Removes every effect and returns true when there was one. */
    public static boolean clearEffects(int id) {
        boolean any = !effects(id).isEmpty();
        removeEffect(id, null);
        return any;
    }

    // Attributes

    /** Reads one attribute. */
    static MagnetiteAttributeInstance.@Nullable State attributeState(int id, Attribute attribute) {
        HostCall.Result r = ask(request(id, ATTRIBUTE).text(attribute.getKey().toString()));
        if (!r.ok()) {
            return null;
        }
        return MagnetiteAttributeInstance.State.read(r.reader());
    }

    /** Wraps one attribute as a live instance. */
    public static @Nullable AttributeInstance attribute(int id, Attribute attribute) {
        MagnetiteAttributeInstance.State first = attributeState(id, attribute);
        return first == null ? null : new MagnetiteAttributeInstance(id, attribute, first);
    }

    // Damage and motion

    /** Damages an entity. */
    public static void damage(int id, double amount, @Nullable Entity source) {
        String type = source instanceof Player ? "minecraft:player_attack"
                : source instanceof LivingEntity ? "minecraft:mob_attack" : "minecraft:generic";
        call(dbl(request(id, DAMAGE), amount).i32(source == null ? -1 : source.getEntityId()).text(type));
    }

    // Flags of a hit.
    private static final int KILLS = 1;
    private static final int ASKED = 2;

    /** Damages an entity with a damage source whose causing entity is the attacker. */
    public static void damage(int id, double amount, DamageSource source) {
        damage(id, amount, source, false);
    }

    /** Damages an entity whose plugin class may know of the hit already. */
    static void damage(int id, double amount, DamageSource source, boolean asked) {
        Entity by = source.getCausingEntity() != null ? source.getCausingEntity() : source.getDirectEntity();
        Entity direct = source.getDirectEntity() != null ? source.getDirectEntity() : by;
        DamageCause cause = source instanceof MagnetiteDamageSource own ? own.cause() : null;
        call(dbl(request(id, DAMAGE), amount).i32(by == null ? -1 : by.getEntityId())
                .text(source.getDamageType().getKey().toString()).i32(asked ? ASKED : 0).text(cause == null ? "" : cause.name())
                .i32(direct == null ? -1 : direct.getEntityId()));
    }

    /** Ends the life of an entity with a damage source and no hit. */
    static void kill(int id, DamageSource source) {
        kill(id, source, false);
    }

    /** Ends the life of an entity whose plugin class may know of it already. */
    static void kill(int id, DamageSource source, boolean asked) {
        Entity by = source.getCausingEntity() != null ? source.getCausingEntity() : source.getDirectEntity();
        call(dbl(request(id, DAMAGE), 0).i32(by == null ? -1 : by.getEntityId())
                .text(source.getDamageType().getKey().toString()).i32(asked ? KILLS | ASKED : KILLS));
    }

    /** Sets the motion of an entity. */
    public static void velocity(int id, Vector v) {
        v.checkFinite();
        call(dbl(dbl(dbl(request(id, VELOCITY), v.getX()), v.getY()), v.getZ()));
    }

    /** Reads the motion of an entity. */
    public static Vector velocity(int id) {
        return vector(id, VELOCITY_GET);
    }

    /** Reads how an entity moved last. */
    static Vector movement(int id) {
        return vector(id, MOVEMENT);
    }

    private static Vector vector(int id, int what) {
        HostCall.Result r = ask(request(id, what));
        if (!r.ok()) {
            return new Vector();
        }
        Wire.Reader in = r.reader();
        return new Vector(dbl(in), dbl(in), dbl(in));
    }

    // Scoreboard tags

    /** Lists the scoreboard tags. */
    public static Set<String> tags(int id) {
        Set<String> out = new LinkedHashSet<>();
        HostCall.Result r = ask(request(id, TAGS));
        if (r.ok()) {
            Wire.Reader in = r.reader();
            int n = in.i32();
            for (int i = 0; i < n; i++) {
                out.add(in.text());
            }
        }
        return out;
    }

    /** Adds a scoreboard tag. */
    public static boolean addTag(int id, String tag) {
        Set<String> now = tags(id);
        if (now.contains(tag) || now.size() >= 1024) {
            return false;
        }
        call(request(id, TAG_ADD).text(tag));
        return true;
    }

    /** Removes a scoreboard tag and returns true when it was there. */
    public static boolean removeTag(int id, String tag) {
        if (!tags(id).contains(tag)) {
            return false;
        }
        call(request(id, TAG_REMOVE).text(tag));
        return true;
    }
}
