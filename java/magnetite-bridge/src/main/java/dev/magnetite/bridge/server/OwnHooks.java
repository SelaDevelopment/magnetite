package dev.magnetite.bridge.server;

import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.vanilla.OwnEntities;
import dev.magnetite.bridge.vanilla.OwnEntities.Answer;
import org.bukkit.damage.DamageSource;
import org.bukkit.entity.Entity;
import org.bukkit.entity.LivingEntity;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** Asks the entity classes that plugins write what they do. */
public final class OwnHooks {

    /** The id of the event. */
    public static final int OWN_ENTITY = 347;

    // What Rust asks.
    private static final int HURT = 1;
    private static final int DIE = 1 << 1;
    private static final int KILL = 1 << 2;
    private static final int REMOVE = 1 << 3;
    private static final int INTERACT = 1 << 4;
    private static final int USE = 1 << 5;
    private static final int TOUCH = 1 << 6;
    private static final int PUSH = 1 << 7;
    private static final int RIDE = 1 << 8;
    private static final int CARRY = 1 << 9;
    private static final int VOICE = 1 << 10;
    private static final int ATTACK = 1 << 11;
    private static final int SHOOT = 1 << 12;

    // Bits of the answer.
    private static final int DONE = 2;
    private static final int YES = 4;

    private OwnHooks() {
    }

    static void add() {
        Hooks.on(OWN_ENTITY, "OWN_ENTITY", OwnHooks::ask);
    }

    private static byte[] ask(EventIn in) {
        int id = in.i32();
        int what = in.i32();
        return switch (what) {
            case HURT -> answer(OwnEntities.hurt(id, source(in), in.f64()));
            case DIE -> answer(OwnEntities.die(id, source(in)));
            case KILL -> answer(OwnEntities.kill(id));
            case REMOVE -> answer(OwnEntities.remove(id, in.flag()));
            case INTERACT, USE -> {
                MagnetitePlayer player = in.player(in.i32());
                boolean main = in.i32() == 0;
                double[] at = in.vec();
                yield player == null ? Hooks.NONE : answer(OwnEntities.click(id, what == USE, player, main,
                        new Vector(at[0], at[1], at[2])));
            }
            case TOUCH -> {
                MagnetitePlayer player = in.player(in.i32());
                yield player == null ? Hooks.NONE : answer(OwnEntities.touch(id, player));
            }
            case PUSH -> push(id, in.byId(in.i32()), in.vec());
            case RIDE, CARRY -> {
                Entity other = in.byId(in.i32());
                yield other == null ? Hooks.NONE : answer(OwnEntities.ride(id, what == CARRY, other, in.flag()));
            }
            case ATTACK -> {
                Entity target = in.byId(in.i32());
                yield target == null ? Hooks.NONE : answer(OwnEntities.attack(id, target));
            }
            case SHOOT -> {
                Entity target = in.byId(in.i32());
                double power = in.f64();
                yield target instanceof LivingEntity living ? answer(OwnEntities.shoot(id, living, power))
                        : Hooks.NONE;
            }
            case VOICE -> {
                int which = in.i32();
                DamageSource source = in.hasMore() ? source(in) : null;
                OwnEntities.Voice voice = OwnEntities.voice(id, which, source);
                Wire.Writer out = EventIn.result(false, voice.chosen() ? DONE | YES : DONE).text(voice.key());
                yield EventIn.dbl(EventIn.dbl(out, voice.volume()), voice.pitch()).toBytes();
            }
            default -> Hooks.NONE;
        };
    }

    private static DamageSource source(EventIn in) {
        return GameEvents.hit(in.server, in.in).source();
    }

    private static byte[] answer(Answer answer) {
        return switch (answer) {
            case USUAL -> Hooks.NONE;
            case NO -> EventIn.result(false, DONE).toBytes();
            case YES -> EventIn.result(false, DONE | YES).toBytes();
        };
    }

    private static byte[] push(int id, @Nullable Entity by, double[] push) {
        if (by == null) {
            return Hooks.NONE;
        }
        Vector left = OwnEntities.push(id, by, new Vector(push[0], push[1], push[2]));
        Wire.Writer out = EventIn.result(false, DONE);
        return EventIn.dbl(EventIn.dbl(EventIn.dbl(out, left.getX()), left.getY()), left.getZ()).toBytes();
    }
}
