package dev.magnetite.bridge.entity;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;

import java.lang.reflect.Field;
import java.lang.reflect.Method;
import org.bukkit.entity.IceBall;
import org.bukkit.entity.Snowball;
import org.junit.jupiter.api.Test;

/** The projectile table of the launcher. */
class LauncherTest {

    // The key and power of a projectile class by the private table lookup.
    private static Object launch(Class<?> type) throws Exception {
        Method m = Launcher.class.getDeclaredMethod("launchOf", Class.class);
        m.setAccessible(true);
        return m.invoke(null, type);
    }

    private static Object field(Object record, String name) throws Exception {
        Field f = record.getClass().getDeclaredField(name);
        f.setAccessible(true);
        return f.get(record);
    }

    @Test
    void iceBallsThrowLikeSnowballs() throws Exception {
        Object ice = launch(IceBall.class);
        assertNotNull(ice);
        assertEquals("minecraft:ice_ball", field(ice, "key"));
        assertEquals(1.5F, field(ice, "power"));
        Object snow = launch(Snowball.class);
        assertEquals("minecraft:snowball", field(snow, "key"));
        assertEquals(field(snow, "power"), field(ice, "power"));
        assertEquals(field(snow, "kind"), field(ice, "kind"));
    }
}
