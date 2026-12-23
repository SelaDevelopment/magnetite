// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.map;

import java.util.ArrayList;
import java.util.List;
import org.bukkit.map.MapCursor;

/** The picture of a map. */
public class RenderData {

    /** The marks on the map. */
    public final List<MapCursor> cursors = new ArrayList<>();
    /** The color of every pixel. */
    public byte[] buffer = new byte[128 * 128];
}
