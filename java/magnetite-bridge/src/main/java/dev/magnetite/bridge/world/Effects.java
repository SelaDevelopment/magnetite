package dev.magnetite.bridge.world;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.inventory.ItemCodec;
import java.util.Locale;
import org.bukkit.Color;
import org.bukkit.Particle;
import org.bukkit.Registry;
import org.bukkit.Sound;
import org.bukkit.SoundCategory;
import org.bukkit.block.data.BlockData;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** Sounds, particles and fake blocks sent through Rust, where target minus one means the world. */
public final class Effects {

    /** Every player of the world in range. */
    public static final int WORLD = -1;
    /** Any sound category for stops. */
    public static final int ANY = -1;

    private Effects() {
    }

    /** Returns the namespaced name of a sound. */
    public static String name(Sound sound) {
        return Registry.SOUNDS.getKeyOrThrow(sound).asString();
    }

    /** Returns the vanilla sound source id of a category. */
    public static int source(SoundCategory category) {
        return category.ordinal();
    }

    /** Plays a sound at a position to a player or the whole world. */
    public static void sound(int world, int target, String sound, int source, double x, double y, double z,
            float volume, float pitch, long seed) {
        send(world, 0, target, sound, source, x, y, z, -1, volume, pitch, seed);
    }

    /** Plays a sound that follows an entity, using its position for the range check. */
    public static void soundAt(int world, int target, String sound, int source, int entity, double x, double y,
            double z, float volume, float pitch, long seed) {
        send(world, 1, target, sound, source, x, y, z, entity, volume, pitch, seed);
    }

    private static void send(int world, int mode, int target, String sound, int source, double x, double y,
            double z, int entity, float volume, float pitch, long seed) {
        Wire.Writer w = new Wire.Writer().i32(mode).i32(target).text(key(sound)).i32(source)
                .i64(Double.doubleToLongBits(x)).i64(Double.doubleToLongBits(y)).i64(Double.doubleToLongBits(z))
                .i32(entity).f32(volume).f32(pitch).i64(seed);
        HostCall.call(HostCall.SOUND, world, w.toBytes());
    }

    /** Stops sounds for one player, with an empty name or ANY source matching all. */
    public static void stop(int player, String sound, int source) {
        Wire.Writer w = new Wire.Writer().i32(2).i32(player).text(sound.isEmpty() ? "" : key(sound)).i32(source);
        HostCall.call(HostCall.SOUND, 0, w.toBytes());
    }

    // Plain names get the minecraft namespace, like vanilla resource locations.
    private static String key(String sound) {
        String lower = sound.toLowerCase(Locale.ROOT);
        return lower.indexOf(':') < 0 ? "minecraft:" + lower : lower;
    }

    /** Spawns particles for a player or the whole world. */
    public static void particle(int world, int target, Particle particle, double x, double y, double z, int count,
            double[] offsets, double[] speeds, @Nullable Object data, boolean force, int randomization) {
        Wire.Writer w = new Wire.Writer().i32(target).text(particle.getKey().asString());
        if (!options(w, particle, data)) {
            return;
        }
        w.i64(Double.doubleToLongBits(x)).i64(Double.doubleToLongBits(y)).i64(Double.doubleToLongBits(z));
        for (double v : offsets) {
            w.f32((float) v);
        }
        for (double v : speeds) {
            w.f32((float) v);
        }
        w.i32(count).i32(force ? 1 : 0).i32(randomization);
        HostCall.call(HostCall.PARTICLE, world, w.toBytes());
    }

    // Writes the options in the shape Rust expects, false for data Magnetite cannot send.
    private static boolean options(Wire.Writer w, Particle particle, @Nullable Object data) {
        Class<?> type = particle.getDataType();
        if (type == Void.class || data == null) {
            if (type != Void.class) {
                throw new IllegalArgumentException("Particle " + particle + " needs " + type.getSimpleName() + " data");
            }
            w.i32(0);
            return true;
        }
        if (!type.isInstance(data)) {
            throw new IllegalArgumentException("Particle " + particle + " needs " + type.getSimpleName() + " data, not "
                    + data.getClass().getSimpleName());
        }
        switch (data) {
            case BlockData block -> w.i32(1).i32(StateBlockData.stateOf(block));
            case Particle.DustTransition dust -> w.i32(3).i32(dust.getColor().asRGB())
                    .i32(dust.getToColor().asRGB()).f32(dust.getSize());
            case Particle.DustOptions dust -> w.i32(2).i32(dust.getColor().asRGB()).f32(dust.getSize());
            case Color color -> w.i32(4).i32(color.asARGB());
            case ItemStack item -> w.i32(5).bytes(ItemCodec.encode(item));
            case Float f when particle == Particle.SCULK_CHARGE -> w.i32(6).f32(f);
            case Float f -> w.i32(8).f32(f);
            case Integer i -> w.i32(7).i32(i);
            case Particle.Spell spell -> w.i32(9).i32(spell.getColor().asRGB()).f32(spell.getPower());
            case Particle.Trail trail -> w.i32(10).i64(Double.doubleToLongBits(trail.getTarget().getX()))
                    .i64(Double.doubleToLongBits(trail.getTarget().getY()))
                    .i64(Double.doubleToLongBits(trail.getTarget().getZ()))
                    .i32(trail.getColor().asARGB()).i32(trail.getDuration());
            default -> {
                return false;
            }
        }
        return true;
    }

    /** Shows fake blocks to one player from x, y, z and state id records. */
    public static void blocks(int player, int[] records) {
        Wire.Writer w = new Wire.Writer().i32(player).i32(records.length / 4);
        for (int v : records) {
            w.i32(v);
        }
        HostCall.call(HostCall.BLOCK_CHANGE, 0, w.toBytes());
    }
}
