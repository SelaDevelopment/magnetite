package dev.magnetite.bridge.entity;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.entity.Launcher.Launch;
import dev.magnetite.bridge.nbt.Nbt;
import java.util.List;
import java.util.Map;
import java.util.function.Consumer;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.block.Block;
import org.bukkit.block.BlockFace;
import org.bukkit.block.data.Directional;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Projectile;
import org.bukkit.inventory.ItemStack;
import org.bukkit.projectiles.BlockProjectileSource;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** A dispenser that launches projectiles out of its front. */
public record BlockLauncher(Block block) implements BlockProjectileSource {

    /** How a dispenser shoots. */
    private record Shot(float power, float uncertainty, double ahead, double up) {
    }

    private static final Shot PLAIN = new Shot(1.1F, 6.0F, 0.7, 0.1);
    private static final Shot BOTTLE = new Shot(1.375F, 3.0F, 0.7, 0.1);
    private static final Shot CHARGE = new Shot(1.0F, 6.6666665F, 1.0, 0);
    private static final Shot ROCKET = new Shot(0.5F, 1.0F, 0.625, 0);

    private static @Nullable Shot shotOf(String type) {
        return switch (type) {
            case "minecraft:snowball", "minecraft:egg", "minecraft:arrow", "minecraft:spectral_arrow" -> PLAIN;
            case "minecraft:experience_bottle", "minecraft:splash_potion", "minecraft:lingering_potion" -> BOTTLE;
            case "minecraft:small_fireball", "minecraft:wind_charge" -> CHARGE;
            case "minecraft:firework_rocket" -> ROCKET;
            default -> null;
        };
    }

    @Override
    public Block getBlock() {
        return block;
    }

    @Override
    @SuppressWarnings("unchecked")
    public <T extends Projectile> T launchProjectile(Class<? extends T> projectile, @Nullable Vector velocity,
            @Nullable Consumer<? super T> function) {
        Preconditions.checkArgument(block.getType() == Material.DISPENSER, "Block is no longer dispenser");
        Launch launch = Launcher.launchOf(projectile);
        Shot shot = launch == null ? null : shotOf(launch.key());
        Preconditions.checkArgument(shot != null, "Projectile not supported");
        BlockFace face = block.getBlockData() instanceof Directional d ? d.getFacing() : BlockFace.NORTH;
        Vector way = face.getDirection();
        Location at = block.getLocation().add(0.5, 0.5 + shot.up(), 0.5).add(way.clone().multiply(shot.ahead()));
        Vector motion = Launcher.shoot(way, shot.power(), shot.uncertainty());
        Map<String, Object> nbt = Nbt.compound();
        nbt.put("Motion", List.of(motion.getX(), motion.getY(), motion.getZ()));
        double flat = Math.sqrt(motion.getX() * motion.getX() + motion.getZ() * motion.getZ());
        nbt.put("Rotation", List.of((float) Math.toDegrees(Math.atan2(motion.getX(), motion.getZ())),
                (float) Math.toDegrees(Math.atan2(motion.getY(), flat))));
        if (launch.key().endsWith("arrow")) {
            nbt.put("pickup", (byte) 1);
        }
        if (launch.key().endsWith("_potion")) {
            Object item = Launcher.itemNbt(new ItemStack(launch.key().equals("minecraft:lingering_potion")
                    ? Material.LINGERING_POTION : Material.SPLASH_POTION));
            if (item != null) {
                nbt.put("Item", item);
            }
        }
        return HeldSpawn.spawn(() -> {
            Entity spawned = MagnetiteMob.spawn(at, launch.key(), Nbt.encode(nbt));
            if (spawned == null) {
                throw new IllegalStateException("Could not launch " + projectile.getSimpleName());
            }
            return (T) spawned;
        }, out -> {
            if (velocity != null) {
                out.setVelocity(velocity);
            }
            if (function != null) {
                function.accept(out);
            }
        });
    }
}
