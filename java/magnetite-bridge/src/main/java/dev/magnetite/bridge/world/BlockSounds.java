package dev.magnetite.bridge.world;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.Sound;
import org.bukkit.SoundGroup;
import org.bukkit.util.BoundingBox;
import org.bukkit.util.VoxelShape;
import org.jspecify.annotations.Nullable;

/** Sound groups and collision shapes of block states, read from Rust through the host call. */
final class BlockSounds {

    private BlockSounds() {
    }

    // Sound sets that leave a sound out send an empty name, which Paper reports as null.
    private static @Nullable Sound sound(String key) {
        if (key.isEmpty()) {
            return null;
        }
        NamespacedKey k = NamespacedKey.fromString(key);
        return k == null ? null : Registry.SOUNDS.get(k);
    }

    /** Reads the sound group of a state. */
    static SoundGroup of(int state) {
        HostCall.Result r = HostCall.call(HostCall.BLOCK_SOUND, 0, new Wire.Writer().i32(state).toBytes());
        if (!r.ok()) {
            throw new IllegalArgumentException("Unknown block state " + state);
        }
        Wire.Reader in = r.reader();
        float volume = (float) Double.longBitsToDouble(in.i64());
        float pitch = (float) Double.longBitsToDouble(in.i64());
        Sound breakSound = sound(in.text());
        Sound step = sound(in.text());
        Sound place = sound(in.text());
        Sound hit = sound(in.text());
        Sound fall = sound(in.text());
        return new SoundGroup() {
            @Override
            public float getVolume() {
                return volume;
            }

            @Override
            public float getPitch() {
                return pitch;
            }

            @Override
            public @Nullable Sound getBreakSound() {
                return breakSound;
            }

            @Override
            public @Nullable Sound getStepSound() {
                return step;
            }

            @Override
            public @Nullable Sound getPlaceSound() {
                return place;
            }

            @Override
            public @Nullable Sound getHitSound() {
                return hit;
            }

            @Override
            public @Nullable Sound getFallSound() {
                return fall;
            }
        };
    }

    /** Reads the collision boxes of a state in block space. */
    static VoxelShape shape(int state) {
        HostCall.Result r = HostCall.call(HostCall.BLOCK_SHAPE, 0, new Wire.Writer().i32(state).toBytes());
        List<BoundingBox> boxes = new ArrayList<>();
        if (r.ok()) {
            Wire.Reader in = r.reader();
            int n = in.i32();
            for (int i = 0; i < n; i++) {
                double[] v = new double[6];
                for (int j = 0; j < 6; j++) {
                    v[j] = Double.longBitsToDouble(in.i64());
                }
                boxes.add(new BoundingBox(v[0], v[1], v[2], v[3], v[4], v[5]));
            }
        }
        return new VoxelShape() {
            @Override
            public Collection<BoundingBox> getBoundingBoxes() {
                return new ArrayList<>(boxes);
            }

            @Override
            public boolean overlaps(BoundingBox other) {
                for (BoundingBox b : boxes) {
                    if (b.overlaps(other)) {
                        return true;
                    }
                }
                return false;
            }
        };
    }
}
