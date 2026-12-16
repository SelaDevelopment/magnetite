package dev.magnetite.bridge;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;

import com.destroystokyo.paper.event.inventory.PrepareResultEvent;
import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.server.Text;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.format.NamedTextColor;
import org.bukkit.Bukkit;
import org.bukkit.Material;
import org.bukkit.block.sign.Side;
import org.bukkit.event.block.SignChangeEvent;
import org.bukkit.event.enchantment.EnchantItemEvent;
import org.bukkit.event.enchantment.PrepareItemEnchantEvent;
import org.bukkit.event.entity.EntityPickupItemEvent;
import org.bukkit.event.entity.EntityShootBowEvent;
import org.bukkit.event.entity.LingeringPotionSplashEvent;
import org.bukkit.event.inventory.PrepareAnvilEvent;
import org.bukkit.event.player.PlayerAttemptPickupItemEvent;
import org.bukkit.event.player.PlayerPickupItemEvent;
import org.bukkit.event.world.ChunkUnloadEvent;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.ItemStack;
import org.bukkit.plugin.Plugin;

/** Values plugins set on events and what Rust hears of them. */
@SuppressWarnings({"deprecation", "removal"})
final class ValueEventHarness extends BodyEventHarness {

    private ValueEventHarness(HookEventHarness.OnServer server, Plugin plugin) {
        super(server, plugin);
    }

    static void run(HookEventHarness.OnServer server) throws Exception {
        ValueEventHarness h = new ValueEventHarness(server, Bukkit.getPluginManager().getPlugin("AdapterBase"));
        try {
            h.flights();
            h.shots();
            h.clouds();
            h.chunks();
            h.signs();
            h.enchanting();
        } finally {
            h.forget();
        }
    }

    private byte[] touch(int left) throws Exception {
        byte[] eight = ItemCodec.encode(new ItemStack(Material.STONE, 8));
        return fire(32, doubles(new Wire.Writer().i32(STEVE).bytes(eight).i32(301), 1, 64, 1).i32(left));
    }

    // Bit 4 makes the item fly to the player.
    private void flights() throws Exception {
        String[] stage = {""};
        boolean[] flies = {true};
        on(PlayerAttemptPickupItemEvent.class, e -> {
            if (stage[0].equals("attempt")) {
                refuse(e);
                e.setFlyAtPlayer(flies[0]);
            }
        });
        on(PlayerPickupItemEvent.class, e -> {
            if (stage[0].equals("player")) {
                refuse(e);
                e.setFlyAtPlayer(flies[0]);
            } else if (stage[0].equals("silent")) {
                e.setFlyAtPlayer(false);
            }
        });
        on(EntityPickupItemEvent.class, e -> e.setCancelled(stage[0].equals("entity")));
        assertArrayEquals(new byte[] {4}, touch(3));
        for (String refused : new String[] {"attempt", "player"}) {
            stage[0] = refused;
            flies[0] = true;
            assertEquals(5, touch(3)[0], refused);
            flies[0] = false;
            assertEquals(1, touch(3)[0], refused);
        }
        stage[0] = "entity";
        assertEquals(1, touch(3)[0]);
        stage[0] = "silent";
        assertEquals(0, touch(3)[0]);
        stage[0] = "attempt";
        forget();
    }

    private Wire.Reader shoot() throws Exception {
        Wire.Writer bow = who(STEVE, "player").bytes(GOLD).bytes(STONES);
        byte[] answer = fire(116, doubles(entity(bow, 70, "arrow").i32(0), 0.5).i32(1));
        assertEquals(0, answer[0]);
        return rest(answer);
    }

    private void shots() throws Exception {
        boolean[] swap = {false};
        on(EntityShootBowEvent.class, e -> {
            seen.add(e.getProjectile().getType() + " " + e.getForce());
            e.setConsumeItem(swap[0]);
            if (swap[0]) {
                e.setProjectile(e.getEntity());
            }
        });
        Wire.Reader same = shoot();
        assertEquals("0 1", same.i32() + " " + same.i32());
        swap[0] = true;
        Wire.Reader other = shoot();
        assertEquals("1 0", other.i32() + " " + other.i32());
        expect("ARROW 0.5", "ARROW 0.5");
    }

    private void clouds() throws Exception {
        on(LingeringPotionSplashEvent.class, e -> {
            seen.add(e.getAreaEffectCloud().getEntityId() + " " + e.allowsEmptyCreation());
            e.allowsEmptyCreation(true);
        });
        byte[] bottle = ItemCodec.encode(new ItemStack(Material.SPLASH_POTION));
        Wire.Writer potion = entity(new Wire.Writer().i32(0).i32(1), 71, "lingering_potion").bytes(bottle);
        byte[] answer = fire(122, entity(potion.i32(-1).i32(0), 72, "area_effect_cloud"));
        assertEquals(0, answer[0]);
        assertEquals(1, rest(answer).i32());
        expect("72 false");
    }

    private void chunks() throws Exception {
        on(ChunkUnloadEvent.class, e -> {
            seen.add(e.getChunk().getX() + " " + e.getChunk().getZ() + " " + e.isSaveChunk());
            e.setSaveChunk(e.getChunk().getX() != 2);
        });
        assertEquals(1, fire(42, new Wire.Writer().i32(2).i32(3).i32(0).i32(0))[0]);
        assertEquals(0, fire(42, new Wire.Writer().i32(4).i32(3).i32(0).i32(0)).length);
        expect("2 3 true", "4 3 true");
    }

    private void signs() throws Exception {
        on(SignChangeEvent.class, e -> {
            seen.add(e.getSide() + " " + e.getLine(0) + " " + e.line(0).color());
            e.line(1, Component.text("Shop", NamedTextColor.GOLD));
        });
        Component typed = Component.text("Hi", NamedTextColor.RED);
        Wire.Writer sign = new Wire.Writer().i32(STEVE).i32(1).i32(2).i32(3).i32(1).text(Text.toJson(typed));
        Wire.Reader lines = rest(fire(25, sign.text("\"\"").text("\"\"").text("\"\"")));
        assertEquals(typed, Text.fromJson(lines.text()));
        assertEquals(Component.text("Shop", NamedTextColor.GOLD), Text.fromJson(lines.text()));
        assertEquals(Component.empty(), Text.fromJson(lines.text()));
        expect(Side.FRONT + " §cHi red");
    }

    private static Wire.Writer table() {
        return new Wire.Writer().i32(STEVE).i32(1).i32(2).i32(3).i32(2).bytes(STONES).bytes(GOLD);
    }

    private void enchanting() throws Exception {
        Inventory[] top = new Inventory[1];
        on(PrepareItemEnchantEvent.class, e -> {
            seen.add(e.getItem().getAmount() + " " + e.getEnchantmentBonus() + " " + e.getInventory().getType());
            refuse(e);
        });
        on(EnchantItemEvent.class, e -> {
            top[0] = e.getInventory();
            seen.add(e.getItem().getAmount() + " " + e.getExpLevelCost() + " " + e.whichButton());
            e.setItem(new ItemStack(Material.GOLD_BLOCK, 7));
        });
        Wire.Writer offers = table().i32(15).i32(0);
        for (int i = 0; i < 3; i++) {
            offers.text("").i32(-1).i32(0);
        }
        assertEquals(1, fire(86, offers)[0]);
        String key = "minecraft:unbreaking";
        assertEquals(0, fire(85, table().i32(9).text(key).i32(2).i32(1).i32(1).text(key).i32(2))[0]);
        assertEquals(7, top[0].getItem(0).getAmount(), "the new item lies in the table");
        expect("3 15 ENCHANTING", "3 9 1");

        on(PrepareResultEvent.class, e -> {
            PrepareAnvilEvent anvil = (PrepareAnvilEvent) e;
            seen.add(anvil.getInventory().getType() + " " + anvil.getResult().getAmount());
            anvil.setResult(null);
        });
        Wire.Writer anvil = new Wire.Writer().i32(STEVE).i32(114).i32(3).bytes(STONES).bytes(GOLD).bytes(STONES);
        byte[] answer = fire(87, anvil.text("Name"));
        assertEquals(2, answer[0]);
        assertEquals(0, rest(answer).bytes().length);
        expect("ANVIL 3");
    }
}
