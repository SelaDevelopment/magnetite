package dev.magnetite.bridge.entity;

import com.google.gson.JsonElement;
import com.google.gson.JsonParser;
import com.google.gson.JsonPrimitive;
import dev.magnetite.bridge.inventory.ItemOps;
import dev.magnetite.bridge.nbt.Nbt;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.ThreadLocalRandom;
import java.util.function.Consumer;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.entity.AbstractArrow;
import org.bukkit.entity.AbstractWindCharge;
import org.bukkit.entity.BreezeWindCharge;
import org.bukkit.entity.DragonFireball;
import org.bukkit.entity.Egg;
import org.bukkit.entity.EnderPearl;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Fireball;
import org.bukkit.entity.Firework;
import org.bukkit.entity.IceBall;
import org.bukkit.entity.LingeringPotion;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.LlamaSpit;
import org.bukkit.entity.Player;
import org.bukkit.entity.Projectile;
import org.bukkit.entity.ShulkerBullet;
import org.bukkit.entity.SmallFireball;
import org.bukkit.entity.Snowball;
import org.bukkit.entity.SpectralArrow;
import org.bukkit.entity.ThrownExpBottle;
import org.bukkit.entity.ThrownPotion;
import org.bukkit.entity.Trident;
import org.bukkit.entity.WitherSkull;
import org.bukkit.inventory.ItemStack;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** Projectiles a living entity launches, shared by players and every other living entity. */
public final class Launcher {

    private Launcher() {
    }


    /** The entity type a projectile class spawns as, and how it leaves the player. */
    private record Launch(String key, int kind, float pitchOffset, float power) {
    }

    private static @Nullable Launch launchOf(Class<?> type) {
        Object[][] table = {
            {Snowball.class, "minecraft:snowball", 0, 0F, 1.5F},
            {IceBall.class, "minecraft:ice_ball", 0, 0F, 1.5F},
            {Egg.class, "minecraft:egg", 0, 0F, 1.5F},
            {EnderPearl.class, "minecraft:ender_pearl", 0, 0F, 1.5F},
            {ThrownExpBottle.class, "minecraft:experience_bottle", 0, -20F, 0.7F},
            {LingeringPotion.class, "minecraft:lingering_potion", 0, -20F, 0.5F},
            {ThrownPotion.class, "minecraft:splash_potion", 0, -20F, 0.5F},
            {SpectralArrow.class, "minecraft:spectral_arrow", 0, 0F, 3.0F},
            {Trident.class, "minecraft:trident", 0, 0F, 2.5F},
            {AbstractArrow.class, "minecraft:arrow", 0, 0F, 3.0F},
            {SmallFireball.class, "minecraft:small_fireball", 1, 0F, 0.1F},
            {WitherSkull.class, "minecraft:wither_skull", 1, 0F, 0.1F},
            {DragonFireball.class, "minecraft:dragon_fireball", 1, 0F, 0.1F},
            {BreezeWindCharge.class, "minecraft:breeze_wind_charge", 1, 0F, 0.1F},
            {AbstractWindCharge.class, "minecraft:wind_charge", 1, 0F, 0.1F},
            {Fireball.class, "minecraft:fireball", 1, 0F, 0.1F},
            {LlamaSpit.class, "minecraft:llama_spit", 2, 0F, 1.5F},
            {ShulkerBullet.class, "minecraft:shulker_bullet", 3, 0F, 0F},
            {Firework.class, "minecraft:firework_rocket", 3, 0F, 0F},
        };
        for (Object[] row : table) {
            if (((Class<?>) row[0]).isAssignableFrom(type)) {
                return new Launch((String) row[1], (Integer) row[2], (Float) row[3], (Float) row[4]);
            }
        }
        return null;
    }

    // Projectile shoot, a direction with a triangle spread of the inaccuracy, scaled by the speed.
    private static Vector shoot(Vector dir, float power, float inaccuracy) {
        ThreadLocalRandom rng = ThreadLocalRandom.current();
        double spread = 0.0172275 * inaccuracy;
        Vector v = dir.clone().normalize();
        v.add(new Vector(spread * (rng.nextDouble() - rng.nextDouble()), spread * (rng.nextDouble() - rng.nextDouble()),
                spread * (rng.nextDouble() - rng.nextDouble())));
        return v.multiply(power);
    }

    /** Launches a projectile from the eyes of a living entity like CraftLivingEntity. */
    @SuppressWarnings("unchecked")
    public static <T extends Projectile> T launch(LivingEntity self, Class<? extends T> projectile,
            @Nullable Vector velocity, @Nullable Consumer<? super T> function) {
        Launch launch = launchOf(projectile);
        if (launch == null) {
            throw new IllegalArgumentException("Projectile not supported " + projectile.getName());
        }
        Location eye = self.getEyeLocation();
        Location at = eye.clone();
        Vector motion;
        float yaw = eye.getYaw();
        float pitch = eye.getPitch();
        switch (launch.kind()) {
            case 0 -> {
                // Like shootFromRotation, the view with the roll, then the movement of the thrower.
                at.subtract(0, 0.1, 0);
                double p = Math.toRadians(pitch + launch.pitchOffset());
                double y = Math.toRadians(yaw);
                Vector dir = new Vector(-Math.sin(y) * Math.cos(Math.toRadians(pitch)), -Math.sin(p),
                        Math.cos(y) * Math.cos(Math.toRadians(pitch)));
                motion = shoot(dir, launch.power(), 1.0F);
                Vector own = self.getVelocity();
                motion.add(new Vector(own.getX(), self.isOnGround() ? 0 : own.getY(), own.getZ()));
            }
            case 1 -> motion = eye.getDirection().normalize().multiply(launch.power());
            case 2 -> motion = shoot(eye.getDirection(), launch.power(), 10.0F);
            default -> motion = new Vector();
        }
        Map<String, Object> nbt = Nbt.compound();
        UUID owner = self.getUniqueId();
        long hi = owner.getMostSignificantBits();
        long lo = owner.getLeastSignificantBits();
        nbt.put("Owner", new int[] {(int) (hi >> 32), (int) hi, (int) (lo >> 32), (int) lo});
        nbt.put("Motion", List.of(motion.getX(), motion.getY(), motion.getZ()));
        double flat = Math.sqrt(motion.getX() * motion.getX() + motion.getZ() * motion.getZ());
        float shotYaw = motion.lengthSquared() == 0 ? yaw : (float) Math.toDegrees(Math.atan2(motion.getX(), motion.getZ()));
        float shotPitch = motion.lengthSquared() == 0 ? pitch : (float) Math.toDegrees(Math.atan2(motion.getY(), flat));
        nbt.put("Rotation", List.of(shotYaw, shotPitch));
        if (launch.kind() == 1) {
            nbt.put("acceleration_power", (double) launch.power());
        }
        if (launch.key().endsWith("_potion")) {
            ItemStack potion = new ItemStack(launch.key().equals("minecraft:lingering_potion")
                    ? Material.LINGERING_POTION : Material.SPLASH_POTION);
            Object item = itemNbt(potion);
            if (item != null) {
                nbt.put("Item", item);
            }
        }
        if (self instanceof Player
                && (launch.key().equals("minecraft:arrow") || launch.key().equals("minecraft:spectral_arrow"))) {
            // Like a player shot arrow, the arrow may be picked up again.
            nbt.put("pickup", (byte) 1);
        }
        Entity spawned = MagnetiteMob.spawn(at, launch.key(), Nbt.encode(nbt));
        if (spawned == null) {
            throw new IllegalStateException("Could not launch " + projectile.getSimpleName());
        }
        T out = (T) spawned;
        if (out instanceof Projectile p) {
            p.setShooter(self);
        }
        if (velocity != null) {
            out.setVelocity(velocity);
        }
        if (function != null) {
            function.accept(out);
        }
        return out;
    }

    // An item in its saved form, the JSON form turned into NBT values.
    private static @Nullable Object itemNbt(ItemStack stack) {
        String json = ItemOps.toJson(stack);
        if (json == null) {
            return null;
        }
        Object v = jsonToNbt(JsonParser.parseString(json));
        if (v instanceof Map<?, ?> m) {
            m.remove("DataVersion");
        }
        return v;
    }

    private static Object jsonToNbt(JsonElement e) {
        if (e.isJsonObject()) {
            Map<String, Object> out = Nbt.compound();
            for (Map.Entry<String, JsonElement> en : e.getAsJsonObject().entrySet()) {
                out.put(en.getKey(), jsonToNbt(en.getValue()));
            }
            return out;
        }
        if (e.isJsonArray()) {
            List<Object> out = new ArrayList<>();
            for (JsonElement x : e.getAsJsonArray()) {
                out.add(jsonToNbt(x));
            }
            return out;
        }
        if (e.isJsonPrimitive()) {
            JsonPrimitive p = e.getAsJsonPrimitive();
            if (p.isBoolean()) {
                return (byte) (p.getAsBoolean() ? 1 : 0);
            }
            if (p.isNumber()) {
                double d = p.getAsDouble();
                if (d == Math.rint(d) && Math.abs(d) <= Integer.MAX_VALUE) {
                    return (int) d;
                }
                return d;
            }
            return p.getAsString();
        }
        return Nbt.compound();
    }
}
