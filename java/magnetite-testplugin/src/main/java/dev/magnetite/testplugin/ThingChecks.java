package dev.magnetite.testplugin;

import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.UUID;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.serializer.plain.PlainTextComponentSerializer;
import org.bukkit.Bukkit;
import org.bukkit.Color;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.Particle;
import org.bukkit.Rotation;
import org.bukkit.World;
import org.bukkit.block.BlockFace;
import org.bukkit.command.CommandSender;
import org.bukkit.entity.AbstractArrow;
import org.bukkit.entity.AreaEffectCloud;
import org.bukkit.entity.Arrow;
import org.bukkit.entity.BlockDisplay;
import org.bukkit.entity.Boat;
import org.bukkit.entity.ChestBoat;
import org.bukkit.entity.Display;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.FallingBlock;
import org.bukkit.entity.Item;
import org.bukkit.entity.ItemDisplay;
import org.bukkit.entity.ItemFrame;
import org.bukkit.entity.TNTPrimed;
import org.bukkit.entity.TextDisplay;
import org.bukkit.entity.minecart.ExplosiveMinecart;
import org.bukkit.entity.minecart.PoweredMinecart;
import org.bukkit.entity.minecart.StorageMinecart;
import org.bukkit.inventory.ItemStack;
import org.bukkit.plugin.java.JavaPlugin;
import org.bukkit.potion.PotionEffect;
import org.bukkit.potion.PotionEffectType;
import org.bukkit.potion.PotionType;

/** Items, arrows, minecarts, boats and displays, read back two ticks later. */
@SuppressWarnings({"deprecation", "removal"})
final class ThingChecks {

    private static final double Z = -6.5;

    private ThingChecks() {
    }

    private static Location at(World w, double x, double y) {
        return new Location(w, x, y, Z);
    }

    private static Entity fresh(World w, Entity e) {
        for (Entity other : w.getEntities()) {
            if (other.getUniqueId().equals(e.getUniqueId())) {
                return other;
            }
        }
        return e;
    }

    private static String stack(ItemStack s) {
        return s == null ? "none" : s.getType() + " " + s.getAmount();
    }

    private static String num(double v) {
        return String.format(Locale.ROOT, "%.2f", v);
    }

    /** Runs the checks. */
    static void run(JavaPlugin plugin, CommandSender sender) {
        World w = Bukkit.getWorlds().get(0);
        List<String> out = new ArrayList<>();
        try {
            spawnAndCheck(plugin, w, sender, out);
        } catch (Throwable e) {
            out.add("failed " + e);
            sender.sendMessage("things failed " + e);
            sender.sendMessage("things done");
        }
        for (String line : out) {
            sender.sendMessage("things " + line);
        }
    }

    private static void spawnAndCheck(JavaPlugin plugin, World w, CommandSender sender, List<String> out) {
        // High up, so the arrow is still in the air and keeps its critical flag when read.
        Arrow arrow = w.spawn(at(w, 2.5, -45), Arrow.class);
        out.add("arrow fresh " + arrow.getPickupStatus() + " " + num(arrow.getDamage()));
        arrow.setDamage(4.5);
        arrow.setPierceLevel(3);
        arrow.setCritical(true);
        arrow.setPickupStatus(AbstractArrow.PickupStatus.CREATIVE_ONLY);
        arrow.setBasePotionType(PotionType.SWIFTNESS);
        arrow.addCustomEffect(new PotionEffect(PotionEffectType.SPEED, 100, 1), true);

        Item item = w.dropItem(at(w, 4.5, -59), new ItemStack(Material.DIAMOND, 5));
        UUID owner = new UUID(1, 2);
        item.setPickupDelay(100);
        item.setUnlimitedLifetime(true);
        item.setOwner(owner);
        item.setItemStack(new ItemStack(Material.EMERALD, 3));

        StorageMinecart chest = w.spawn(at(w, 6.5, -60), StorageMinecart.class);
        chest.getInventory().setItem(4, new ItemStack(Material.DIAMOND, 2));
        chest.setMaxSpeed(0.2);
        chest.setDisplayBlockData(Material.STONE.createBlockData());
        PoweredMinecart furnace = w.spawn(at(w, 8.5, -60), PoweredMinecart.class);
        furnace.setFuel(200);
        ExplosiveMinecart tntCart = w.spawn(at(w, 10.5, -60), ExplosiveMinecart.class);
        out.add("tntcart " + tntCart.isIgnited() + " " + tntCart.getFuseTicks());

        Boat boat = (Boat) w.spawnEntity(at(w, 12.5, -60), EntityType.OAK_BOAT);
        boat.setMaxSpeed(0.8);
        ChestBoat chestBoat = (ChestBoat) w.spawnEntity(at(w, 14.5, -60), EntityType.OAK_CHEST_BOAT);
        chestBoat.getInventory().setItem(0, new ItemStack(Material.STICK, 9));
        out.add("boat " + boat.getBoatMaterial() + " " + chestBoat.getBoatMaterial() + " "
                + chestBoat.getInventory().getSize());

        // A frame hangs on the north side of a stone block.
        w.getBlockAt(16, -60, -8).setType(Material.STONE);
        ItemFrame frame = w.spawn(new Location(w, 16.5, -59.5, -6.97), ItemFrame.class);
        frame.setFacingDirection(BlockFace.SOUTH, true);
        frame.setItem(new ItemStack(Material.COMPASS));
        frame.setRotation(Rotation.FLIPPED_45);
        frame.setItemDropChance(0.5F);

        TextDisplay text = w.spawn(at(w, 18.5, -58), TextDisplay.class);
        text.text(Component.text("hi"));
        text.setShadowed(true);
        text.setAlignment(TextDisplay.TextAlignment.RIGHT);
        text.setBillboard(Display.Billboard.CENTER);
        text.setViewRange(2F);
        BlockDisplay blockDisplay = w.spawn(at(w, 20.5, -58), BlockDisplay.class);
        blockDisplay.setBlock(Material.STONE.createBlockData());
        ItemDisplay itemDisplay = w.spawn(at(w, 22.5, -58), ItemDisplay.class);
        itemDisplay.setItemStack(new ItemStack(Material.DIAMOND));
        itemDisplay.setItemDisplayTransform(ItemDisplay.ItemDisplayTransform.GUI);

        // High up, so it still falls when the checks read it.
        FallingBlock falling = w.spawnFallingBlock(at(w, 24.5, -40), Material.STONE.createBlockData());
        falling.setDropItem(false);
        falling.setCancelDrop(true);
        falling.setDamagePerBlock(2F);

        TNTPrimed tnt = w.spawn(at(w, 26.5, -60), TNTPrimed.class);
        tnt.setFuseTicks(200);
        tnt.setYield(6F);

        AreaEffectCloud cloud = w.spawn(at(w, 28.5, -60), AreaEffectCloud.class);
        cloud.setRadius(5F);
        cloud.setDuration(400);
        cloud.setBasePotionType(PotionType.SWIFTNESS);
        cloud.addCustomEffect(new PotionEffect(PotionEffectType.REGENERATION, 60, 0), true);
        cloud.setParticle(Particle.DUST, new Particle.DustOptions(Color.RED, 1.5F));

        Bukkit.getScheduler().runTaskLater(plugin, () -> {
            List<String> later = new ArrayList<>();
            try {
                Arrow a = (Arrow) fresh(w, arrow);
                later.add("arrow " + num(a.getDamage()) + " " + a.getPierceLevel() + " " + a.isCritical() + " "
                        + a.getPickupStatus() + " " + a.hasCustomEffect(PotionEffectType.SPEED) + " "
                        + a.getBasePotionType());
                Item i = (Item) fresh(w, item);
                later.add("item " + stack(i.getItemStack()) + " " + i.isUnlimitedLifetime() + " "
                        + owner.equals(i.getOwner()) + " " + (i.getPickupDelay() > 90));
                StorageMinecart c = (StorageMinecart) fresh(w, chest);
                later.add("chestcart " + stack(c.getInventory().getItem(4)) + " " + num(c.getMaxSpeed()) + " "
                        + c.getDisplayBlockData().getMaterial() + " " + c.getInventory().getSize());
                PoweredMinecart f = (PoweredMinecart) fresh(w, furnace);
                later.add("furnace " + (f.getFuel() > 190 && f.getFuel() <= 200));
                Boat b = (Boat) fresh(w, boat);
                ChestBoat cb = (ChestBoat) fresh(w, chestBoat);
                later.add("boats " + num(b.getMaxSpeed()) + " " + stack(cb.getInventory().getItem(0)));
                ItemFrame fr = (ItemFrame) fresh(w, frame);
                later.add("frame " + stack(fr.getItem()) + " " + fr.getRotation() + " "
                        + num(fr.getItemDropChance()) + " " + fr.getFacing());
                TextDisplay t = (TextDisplay) fresh(w, text);
                later.add("text " + PlainTextComponentSerializer.plainText().serialize(t.text()) + " "
                        + t.isShadowed() + " " + t.getAlignment() + " " + t.getBillboard() + " "
                        + num(t.getViewRange()));
                BlockDisplay bd = (BlockDisplay) fresh(w, blockDisplay);
                ItemDisplay id = (ItemDisplay) fresh(w, itemDisplay);
                later.add("displays " + bd.getBlock().getMaterial() + " " + stack(id.getItemStack()) + " "
                        + id.getItemDisplayTransform());
                FallingBlock fb = (FallingBlock) fresh(w, falling);
                later.add("falling " + fb.getBlockData().getMaterial() + " " + fb.getDropItem() + " "
                        + fb.getCancelDrop() + " " + fb.canHurtEntities() + " " + num(fb.getDamagePerBlock()));
                TNTPrimed tn = (TNTPrimed) fresh(w, tnt);
                later.add("tnt " + (tn.getFuseTicks() > 190 && tn.getFuseTicks() <= 200) + " "
                        + num(tn.getYield()));
                AreaEffectCloud cl = (AreaEffectCloud) fresh(w, cloud);
                later.add("cloud " + num(cl.getRadius()) + " " + cl.getDuration() + " " + cl.getBasePotionType()
                        + " " + cl.getCustomEffects().size() + " " + cl.getParticle());
                // The TNT goes before it blows, the rest stays for the server side checks.
                tn.remove();
            } catch (Throwable e) {
                later.add("failed " + e);
            }
            for (String line : later) {
                sender.sendMessage("things " + line);
            }
            sender.sendMessage("things done");
        }, 2L);
    }
}
