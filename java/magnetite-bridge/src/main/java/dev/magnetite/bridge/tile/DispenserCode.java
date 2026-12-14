package dev.magnetite.bridge.tile;

import dev.magnetite.bridge.entity.BlockLauncher;
import org.bukkit.Material;
import org.bukkit.block.Block;
import org.jspecify.annotations.Nullable;

/** The methods that make a dispenser or a dropper work at once. */
final class DispenserCode implements TileCode {

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "dispense" -> {
                return is(t, Material.DISPENSER) && t.act(TileAction.DISPENSE, 0, 0) != 0;
            }
            case "drop" -> {
                if (is(t, Material.DROPPER)) {
                    t.act(TileAction.DISPENSE, 1, 0);
                }
                return null;
            }
            case "getBlockProjectileSource" -> {
                Block block = t.state().getBlock();
                return block.getType() == Material.DISPENSER ? new BlockLauncher(block) : null;
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
    }

    private static boolean is(TileAccess t, Material type) {
        t.requireLive();
        return t.placed() && t.state().getBlock().getType() == type;
    }
}
