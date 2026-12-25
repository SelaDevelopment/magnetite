package dev.magnetite.bridge.vanilla;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.google.common.collect.ImmutableMultimap;
import com.mojang.authlib.GameProfile;
import com.mojang.authlib.exceptions.AuthenticationUnavailableException;
import com.mojang.authlib.minecraft.SessionService;
import com.mojang.authlib.properties.Property;
import com.mojang.authlib.properties.PropertyMap;
import com.mojang.authlib.services.ProfileResult;
import dev.magnetite.bridge.Wire;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Modifier;
import java.lang.reflect.Proxy;
import java.util.UUID;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.Services;
import org.junit.jupiter.api.Tag;
import org.junit.jupiter.api.Test;

/** Tests account checks through the session service of a plugin. */
@Tag("vanilla")
class SessionCheckVanillaTest {

    // Test classes may not name Minecraft types in their own methods.
    private static final class Made {

        static SessionService service(InvocationHandler answer) {
            return (SessionService) Proxy.newProxyInstance(Made.class.getClassLoader(),
                    new Class<?>[] {SessionService.class}, answer);
        }

        static Wire.Reader ask(InvocationHandler answer) {
            return new Wire.Reader(SessionCheck.ask(service(answer), "Tester", "digest", null));
        }
    }

    @Test
    void aKnownAccountComesWithItsSkin() {
        UUID id = new UUID(3, 4);
        PropertyMap skin = new PropertyMap(ImmutableMultimap.of("textures", new Property("textures", "skin", "seal")));
        Wire.Reader said = Made.ask((proxy, method, args) -> {
            assertEquals("hasJoinedServer", method.getName());
            assertEquals("Tester", args[0]);
            assertEquals("digest", args[1]);
            return new ProfileResult(new GameProfile(id, "Tester", skin));
        });
        assertEquals(1, said.i32());
        assertEquals("Tester", said.text());
        assertEquals(id, new UUID(said.i64(), said.i64()));
        assertEquals(1, said.i32());
        assertEquals("textures", said.text());
        assertEquals("skin", said.text());
        assertEquals(1, said.i32());
        assertEquals("seal", said.text());
        assertFalse(said.hasMore());
    }

    @Test
    void anUnknownAccountAndASilentServiceDiffer() {
        assertEquals(2, Made.ask((proxy, method, args) -> null).i32());
        assertEquals(3, Made.ask((proxy, method, args) -> {
            throw new AuthenticationUnavailableException("away");
        }).i32());
    }

    @Test
    void pluginsMayReplaceTheServicesOfTheServer() throws ReflectiveOperationException {
        int kind = MinecraftServer.class.getDeclaredField("services").getModifiers();
        assertFalse(Modifier.isStatic(kind) || Modifier.isFinal(kind));
        Services own = LiveServices.create();
        assertTrue(LiveServices.isOwn(own.sessionService()));
        assertFalse(LiveServices.isOwn(Made.service((proxy, method, args) -> null)));
    }
}
