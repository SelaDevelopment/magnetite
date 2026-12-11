package dev.magnetite.bridge.world;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;

import org.bukkit.Axis;
import org.bukkit.Color;
import org.bukkit.Effect;
import org.bukkit.Material;
import org.bukkit.block.BlockFace;
import org.junit.jupiter.api.Test;

/** The level event data of the Effect enum and the faces the host calls use. */
class LevelCallsTest {

    @Test
    void effectDataFollowsTheVanillaLevelEventData() {
        assertEquals(15, LevelCalls.effectData(Effect.BONE_MEAL_USE, 15));
        assertEquals(1, LevelCalls.effectData(Effect.EXTINGUISH, true));
        assertEquals(0, LevelCalls.effectData(Effect.EXTINGUISH, false));
        assertEquals(0x123456, LevelCalls.effectData(Effect.POTION_BREAK, Color.fromRGB(0x123456)));
        // Smoke takes the 3D data value of a direction.
        assertEquals(0, LevelCalls.effectData(Effect.SMOKE_SHOOT, BlockFace.DOWN));
        assertEquals(5, LevelCalls.effectData(Effect.SMOKE_SHOOT, BlockFace.EAST));
        assertThrows(IllegalArgumentException.class,
                () -> LevelCalls.effectData(Effect.SMOKE_SHOOT, BlockFace.NORTH_EAST));
        assertEquals(2, LevelCalls.effectData(Effect.ELECTRIC_SPARK, Axis.Z));
        assertEquals(-1, LevelCalls.effectData(Effect.ELECTRIC_SPARK, null));
        assertEquals(0, LevelCalls.effectData(Effect.ENDER_SIGNAL, null));
    }

    @Test
    void onlyRecordsCarryASong() {
        assertEquals("", LevelCalls.effectSong(Effect.RECORD_PLAY, Material.AIR));
        assertEquals("", LevelCalls.effectSong(Effect.RECORD_PLAY, null));
        assertEquals("", LevelCalls.effectSong(Effect.BONE_MEAL_USE, 3));
    }

    @Test
    void facesUseTheBlockFaceOrderOfRust() {
        BlockFace[] order = {BlockFace.DOWN, BlockFace.UP, BlockFace.NORTH, BlockFace.SOUTH, BlockFace.WEST,
            BlockFace.EAST, BlockFace.SELF};
        for (int i = 0; i < order.length; i++) {
            assertEquals(i, LevelCalls.face(order[i]));
        }
        assertEquals(-1, LevelCalls.face(BlockFace.SOUTH_WEST));
    }
}
