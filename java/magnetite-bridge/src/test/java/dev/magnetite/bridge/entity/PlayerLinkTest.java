package dev.magnetite.bridge.entity;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.destroystokyo.paper.profile.ProfileProperty;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.inventory.MagnetiteItemStack;
import dev.magnetite.bridge.map.MapPusher;
import java.lang.reflect.Proxy;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;
import net.kyori.adventure.text.Component;
import org.bukkit.Material;
import org.bukkit.entity.Player;
import org.bukkit.inventory.MerchantRecipe;
import org.junit.jupiter.api.Test;

/** Profile records, plugin merchant trades and item frame map viewers as the host calls send them. */
class PlayerLinkTest {

    private static Player player(int id) {
        return (Player) Proxy.newProxyInstance(Player.class.getClassLoader(), new Class<?>[] {Player.class},
                (proxy, method, args) -> switch (method.getName()) {
                    case "getEntityId" -> id;
                    case "isOnline" -> true;
                    case "hashCode" -> id;
                    case "equals" -> proxy == args[0];
                    default -> null;
                });
    }

    @Test
    void profilePropertiesKeepTheirSignatures() {
        List<ProfileProperty> props = List.of(new ProfileProperty("textures", "skin", "signed"),
                new ProfileProperty("extra", "value"));
        UUID id = UUID.randomUUID();
        Wire.Writer w = new Wire.Writer().text("Steve").i64(id.getMostSignificantBits())
                .i64(id.getLeastSignificantBits());
        PlayerProfiles.writeProperties(w, props);
        MagnetitePlayerProfile profile = PlayerProfiles.readProfile(new Wire.Reader(w.toBytes()));
        assertEquals("Steve", profile.getName());
        assertEquals(id, profile.getId());
        assertEquals(2, profile.getProperties().size());
        assertTrue(profile.getProperties().contains(new ProfileProperty("textures", "skin", "signed")));
        assertTrue(profile.getProperties().contains(new ProfileProperty("extra", "value")));
    }

    @Test
    void pluginMerchantTradesCountOnTheRecipes() {
        PluginMerchant shop = new PluginMerchant(Component.text("Shop"));
        MerchantRecipe first = new MerchantRecipe(new MagnetiteItemStack(Material.EMERALD, 1), 0, 3, false);
        MerchantRecipe second = new MerchantRecipe(new MagnetiteItemStack(Material.DIAMOND, 1), 1, 5, false);
        shop.setRecipes(List.of(first, second));
        Player steve = player(7);
        shop.trader(steve);
        assertSame(shop, PluginMerchant.tradingWith(steve));
        assertNull(PluginMerchant.tradingWith(player(8)));
        /** Player 7 traded the first offer twice and the second once, player 9 never trades. */
        Wire.Writer w = new Wire.Writer().i32(2);
        w.i32(7).i32(1).i32(3);
        w.i32(0).i32(1).i32(-1);
        w.i32(0).i32(0).i32(-1);
        w.i32(1).i32(1).i32(9);
        w.i32(9).i32(0).i32(1).i32(0).i32(1).i32(-1);
        PluginMerchant.apply(new Wire.Reader(w.toBytes()));
        assertEquals(1, first.getUses());
        assertEquals(3, first.getMaxUses());
        assertEquals(2, second.getUses());
        assertEquals(9, second.getMaxUses());
        // The same recipe objects the plugin handed over carry the uses.
        assertSame(first, shop.getRecipe(0));
        assertTrue(shop.isTrading());
        // A closed menu ends the trading once the menu was seen open.
        PluginMerchant.apply(new Wire.Reader(new Wire.Writer().i32(1).i32(7).i32(0).i32(0).toBytes()));
        assertFalse(shop.isTrading());
        assertNull(PluginMerchant.tradingWith(steve));
    }

    @Test
    void framesGiveEachTrackingPlayerTheirMaps() {
        Wire.Writer w = new Wire.Writer().i32(2);
        w.i32(100).i32(3).i32(2).i32(7).i32(8);
        w.i32(101).i32(4).i32(1).i32(7);
        Map<Integer, Set<Integer>> seen = MapPusher.frameViewers(new Wire.Reader(w.toBytes()));
        assertEquals(Set.of(3, 4), seen.get(7));
        assertEquals(Set.of(3), seen.get(8));
        assertNull(seen.get(9));
    }
}
