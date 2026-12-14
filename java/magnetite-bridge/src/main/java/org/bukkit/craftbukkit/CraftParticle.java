package org.bukkit.craftbukkit;

import dev.magnetite.bridge.vanilla.Keys;
import dev.magnetite.bridge.vanilla.Particles;
import net.minecraft.core.particles.ParticleOptions;
import net.minecraft.core.particles.ParticleType;
import net.minecraft.core.registries.BuiltInRegistries;
import org.bukkit.Particle;
import org.bukkit.Registry;
import org.jspecify.annotations.Nullable;

/** Particle conversions under their CraftBukkit name. */
public final class CraftParticle {

    private CraftParticle() {
    }

    /** Returns the Bukkit particle of a Minecraft type. */
    public static Particle minecraftToBukkit(ParticleType<?> minecraft) {
        return Registry.PARTICLE_TYPE.getOrThrow(Keys.of(BuiltInRegistries.PARTICLE_TYPE, minecraft));
    }

    /** Returns the Minecraft type of a particle. */
    public static ParticleType<?> bukkitToMinecraft(Particle bukkit) {
        return Particles.type(bukkit);
    }

    /** Makes the Minecraft options of a particle and its data. */
    public static ParticleOptions createParticleParam(Particle particle, @Nullable Object data) {
        return Particles.options(particle, data);
    }
}
