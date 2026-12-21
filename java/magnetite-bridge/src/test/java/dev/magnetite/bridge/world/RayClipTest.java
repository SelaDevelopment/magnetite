package dev.magnetite.bridge.world;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;

import java.util.List;
import org.bukkit.block.BlockFace;
import org.bukkit.util.BoundingBox;
import org.bukkit.util.Vector;
import org.junit.jupiter.api.Test;

/** Rays against the boxes of a block. */
class RayClipTest {

    private static final List<BoundingBox> CUBE = List.of(new BoundingBox(0, 0, 0, 1, 1, 1));

    private static RayClip.Hit clip(Vector start, Vector ray) {
        return RayClip.clip(CUBE, 4, 60, 4, start, ray);
    }

    @Test
    void aRayAlongAnEdgeHitsTheBlock() {
        RayClip.Hit hit = clip(new Vector(4, 65, 4), new Vector(0, -8, 0));
        assertNotNull(hit);
        assertEquals(0.5, hit.part(), 1e-9);
        assertEquals(BlockFace.UP, hit.face());
        assertNull(clip(new Vector(3.9, 65, 4), new Vector(0, -8, 0)));
    }

    @Test
    void theNearestSideCounts() {
        RayClip.Hit hit = clip(new Vector(2, 60.5, 4.5), new Vector(4, 0, 0));
        assertNotNull(hit);
        assertEquals(0.5, hit.part(), 1e-9);
        assertEquals(BlockFace.WEST, hit.face());
        assertNull(clip(new Vector(2, 60.5, 4.5), new Vector(1.5, 0, 0)));
        assertNull(clip(new Vector(2, 60.5, 4.5), new Vector(-4, 0, 0)));
    }

    @Test
    void aRayFromInsideHitsAtOnce() {
        RayClip.Hit hit = clip(new Vector(4.5, 60.5, 4.5), new Vector(0, 0, 5));
        assertNotNull(hit);
        assertEquals(0.001, hit.part(), 1e-9);
        assertEquals(BlockFace.NORTH, hit.face());
    }
}
