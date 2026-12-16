package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import java.util.function.Consumer;
import java.util.function.Supplier;
import org.bukkit.entity.Entity;
import org.jspecify.annotations.Nullable;

/** Sets an entity up before it joins its world. */
public final class HeldSpawn {

    private static final int HOLD = 20;

    private HeldSpawn() {
    }

    /** Makes an entity that joins once its setup is done. It never joins when the setup throws. */
    public static <T extends @Nullable Entity> T spawn(Supplier<T> make, Consumer<? super T> setup) {
        hold(1, -1);
        @Nullable T entity = null;
        boolean ready = false;
        try {
            entity = make.get();
            if (entity != null) {
                setup.accept(entity);
            }
            ready = true;
            return entity;
        } finally {
            hold(0, ready || entity == null ? -1 : entity.getEntityId());
        }
    }

    private static void hold(int on, int discard) {
        HostCall.call(HostCall.SERVER, 0, new Wire.Writer().i32(HOLD).i32(on).i32(discard).toBytes());
    }
}
