package dev.magnetite.bridge.entity;

import static org.junit.jupiter.api.Assertions.assertDoesNotThrow;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.destroystokyo.paper.profile.PlayerProfile;
import com.destroystokyo.paper.profile.ProfileProperty;
import dev.magnetite.bridge.inventory.ItemMetaHandler;
import dev.magnetite.bridge.inventory.ProfileComponent;
import dev.magnetite.bridge.nbt.Nbt;
import java.lang.reflect.Proxy;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.bukkit.inventory.meta.ItemMeta;
import org.bukkit.inventory.meta.SkullMeta;
import org.junit.jupiter.api.Test;

/** The server without Mojang authlib, as after a failed download. */
class AuthlibAbsentTest {

    private static final String TEXTURES = "eyJ0ZXh0dXJlcyI6e319";
    private static final UUID STEVE = UUID.fromString("00000000-0000-0000-0000-000000000007");

    @Test
    void authlibIsNotOnTheRuntimeClassPath() {
        assertFalse(Authlib.present());
        assertThrows(ClassNotFoundException.class, () -> Class.forName("com.mojang.authlib.Environment"));
    }

    @Test
    void profilesArePlainPaperProfiles() {
        MagnetitePlayerProfile profile = MagnetitePlayerProfile.of(STEVE, "Steve");
        assertSame(MagnetitePlayerProfile.class, profile.getClass());
        assertSame(MagnetitePlayerProfile.class, profile.clone().getClass());
        assertDoesNotThrow(() -> profile.getClass().getMethods());
        assertThrows(NoSuchMethodException.class, () -> profile.getClass().getMethod("getGameProfile"));
        assertThrows(IllegalArgumentException.class, () -> MagnetitePlayerProfile.of(null, null));
    }

    @Test
    void thePlayerClassStaysReflectable() throws NoSuchMethodException {
        assertDoesNotThrow(() -> CraftPlayer.class.getMethods());
        assertDoesNotThrow(() -> CraftPlayer.class.getDeclaredMethods());
        assertDoesNotThrow(() -> MagnetitePlayer.class.getMethods());
        assertDoesNotThrow(() -> CraftPlayer.class.getMethod("getHandle"));
        // Like Paper, getProfile returns the authlib type, and reflection still works without authlib.
        assertEquals("com.mojang.authlib.GameProfile",
                CraftPlayer.class.getMethod("getProfile").getReturnType().getName());
    }

    @Test
    void gameProfilesNeedAuthlib() {
        UnsupportedOperationException e = assertThrows(UnsupportedOperationException.class,
                () -> Authlib.gameProfile(MagnetitePlayerProfile.of(STEVE, "Steve")));
        assertTrue(e.getMessage().contains("libraries.minecraft.net"), e.getMessage());
    }

    @Test
    void skullMetaKeepsTexturesThroughThePaperApi() {
        ItemMeta meta = ItemMetaHandler.create(SkullMeta.class);
        assertTrue(Proxy.isProxyClass(meta.getClass()), meta.getClass().getName());
        SkullMeta skull = (SkullMeta) meta;
        PlayerProfile profile = MagnetitePlayerProfile.of(STEVE, null);
        profile.setProperty(new ProfileProperty("textures", TEXTURES, "signed"));
        skull.setPlayerProfile(profile);
        SkullMeta copy = (SkullMeta) ItemMetaHandler.copy(skull);
        PlayerProfile back = copy.getPlayerProfile();
        assertNotNull(back);
        assertEquals(STEVE, back.getId());
        assertEquals(Set.of(new ProfileProperty("textures", TEXTURES, "signed")), back.getProperties());
        assertSame(MagnetitePlayerProfile.class, back.getClass());
    }

    @Test
    void aHeadWithOnlyTexturesKeepsThem() {
        Map<String, Object> property = Nbt.compound();
        property.put("name", "textures");
        property.put("value", TEXTURES);
        Map<String, Object> nbt = Nbt.compound();
        nbt.put("properties", List.of(property));
        MagnetitePlayerProfile profile = ProfileComponent.read(nbt);
        assertNotNull(profile);
        assertNull(profile.getId());
        assertNull(profile.getName());
        assertEquals(Set.of(new ProfileProperty("textures", TEXTURES)), profile.getProperties());
        assertEquals(Nbt.encode(nbt).length, Nbt.encode(ProfileComponent.write(profile)).length);
        assertNull(ProfileComponent.write(null, null, List.of()));
        assertNull(ProfileComponent.read(Nbt.compound()));
    }
}
