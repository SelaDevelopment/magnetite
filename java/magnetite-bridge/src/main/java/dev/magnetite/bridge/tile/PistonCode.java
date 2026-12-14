package dev.magnetite.bridge.tile;

import java.util.List;
import java.util.Map;
import java.util.StringJoiner;
import org.bukkit.Bukkit;
import org.bukkit.Material;
import org.bukkit.block.BlockFace;
import org.bukkit.block.data.BlockData;
import org.jspecify.annotations.Nullable;

/** What a moving piston block carries and where it goes. */
final class PistonCode implements TileCode {

    private static final List<BlockFace> FACES = List.of(BlockFace.DOWN, BlockFace.UP, BlockFace.NORTH,
            BlockFace.SOUTH, BlockFace.WEST, BlockFace.EAST);

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        return switch (name) {
            case "getMovingBlock" -> moved(t.peek("blockState"));
            case "getDirection" -> FACES.get(Math.floorMod(t.number("facing", 0), FACES.size()));
            case "isExtending" -> t.flag("extending", false);
            case "isPistonHead" -> t.flag("source", false);
            default -> TileTypes.UNHANDLED;
        };
    }

    private static BlockData moved(Map<String, Object> saved) {
        if (!(saved.get("Name") instanceof String id)) {
            return Bukkit.createBlockData(Material.AIR);
        }
        StringJoiner text = new StringJoiner(",", id + "[", "]");
        if (saved.get("Properties") instanceof Map<?, ?> all) {
            all.forEach((k, v) -> text.add(k + "=" + v));
        }
        return Bukkit.createBlockData(text.toString());
    }
}
