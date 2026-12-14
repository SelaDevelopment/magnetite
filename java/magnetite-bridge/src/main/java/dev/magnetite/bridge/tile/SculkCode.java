package dev.magnetite.bridge.tile;

import com.google.common.base.Preconditions;
import io.papermc.paper.math.Position;
import org.bukkit.block.Block;
import org.bukkit.block.CalibratedSculkSensor;
import org.bukkit.entity.Player;
import org.jspecify.annotations.Nullable;

/** The methods of sculk catalysts, sensors and shriekers. */
final class SculkCode implements TileCode {

    private static final String FREQUENCY = "last_vibration_frequency";
    private static final String RANGE = "Paper.ListenerRange";
    private static final String WARNING = "warning_level";
    private static final int SENSOR_RANGE = 8;
    private static final int CALIBRATED_RANGE = 16;

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "bloom" -> {
                bloom(t, a[0], (Integer) a[1]);
                return null;
            }
            case "getLastVibrationFrequency" -> {
                return t.number(FREQUENCY, 0);
            }
            case "setLastVibrationFrequency" -> {
                int frequency = (Integer) a[0];
                Preconditions.checkArgument(0 <= frequency && frequency <= 15,
                        "Vibration frequency must be between 0-15");
                t.put(FREQUENCY, frequency);
                return null;
            }
            case "getListenerRange" -> {
                return t.number(RANGE, vanillaRange(t));
            }
            case "setListenerRange" -> {
                int range = (Integer) a[0];
                Preconditions.checkArgument(range > 0, "Vibration listener range must be greater than 0");
                t.put(RANGE, range == vanillaRange(t) ? null : range);
                return null;
            }
            case "getWarningLevel" -> {
                return t.number(WARNING, 0);
            }
            case "setWarningLevel" -> {
                t.put(WARNING, a[0]);
                return null;
            }
            case "tryShriek" -> {
                t.requirePlaced();
                t.act(TileAction.SHRIEK, a[0] == null ? -1 : ((Player) a[0]).getEntityId(), 0);
                return null;
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
    }

    private static int vanillaRange(TileAccess t) {
        return t.state() instanceof CalibratedSculkSensor ? CALIBRATED_RANGE : SENSOR_RANGE;
    }

    private static void bloom(TileAccess t, @Nullable Object at, int charge) {
        t.requirePlaced();
        int[] p = switch (at) {
            case Block b -> new int[] {b.getX(), b.getY(), b.getZ()};
            case Position b -> new int[] {b.blockX(), b.blockY(), b.blockZ()};
            case null, default -> throw new IllegalArgumentException("The position to bloom at is missing");
        };
        Preconditions.checkArgument(!(at instanceof Block) || charge > 0, "Charge must be positive");
        t.act(t.action(TileAction.BLOOM, charge).i32(p[0]).i32(p[1]).i32(p[2]));
    }
}
