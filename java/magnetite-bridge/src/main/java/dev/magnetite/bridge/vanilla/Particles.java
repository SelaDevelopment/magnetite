package dev.magnetite.bridge.vanilla;

import net.minecraft.core.BlockPos;
import net.minecraft.core.particles.BlockParticleOption;
import net.minecraft.core.particles.BubbleColumnUpParticleOptions;
import net.minecraft.core.particles.ColorParticleOption;
import net.minecraft.core.particles.DustColorTransitionOptions;
import net.minecraft.core.particles.DustParticleOptions;
import net.minecraft.core.particles.GeyserBaseParticleOptions;
import net.minecraft.core.particles.GeyserParticleOptions;
import net.minecraft.core.particles.ItemParticleOption;
import net.minecraft.core.particles.ParticleOptions;
import net.minecraft.core.particles.ParticleType;
import net.minecraft.core.particles.PowerParticleOption;
import net.minecraft.core.particles.SculkChargeParticleOptions;
import net.minecraft.core.particles.ShriekParticleOption;
import net.minecraft.core.particles.SimpleParticleType;
import net.minecraft.core.particles.SpellParticleOption;
import net.minecraft.core.particles.TrailParticleOption;
import net.minecraft.core.particles.VibrationParticleOption;
import net.minecraft.core.particles.WaterCurrentDownParticleOptions;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.level.gameevent.BlockPositionSource;
import net.minecraft.world.phys.Vec3;
import org.bukkit.Color;
import org.bukkit.Location;
import org.bukkit.Particle;
import org.bukkit.Vibration;
import org.bukkit.block.data.BlockData;
import org.bukkit.craftbukkit.inventory.CraftItemStack;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** Makes Minecraft particle options from a Bukkit particle and its data. */
public final class Particles {

    private Particles() {
    }

    /** Returns the Minecraft type of a particle. */
    public static ParticleType<?> type(Particle particle) {
        return Keys.find(BuiltInRegistries.PARTICLE_TYPE, particle.getKey());
    }

    /** Makes the options of a particle, whose data must be of the type the particle names. */
    public static ParticleOptions options(Particle particle, @Nullable Object data) {
        ParticleType<?> type = type(particle);
        if (type instanceof SimpleParticleType simple) {
            return simple;
        }
        if (data == null || !particle.getDataType().isInstance(data)) {
            throw new IllegalArgumentException("Particle " + particle + " needs "
                    + particle.getDataType().getSimpleName() + " data, not " + data);
        }
        return switch (data) {
            case BlockData block -> new BlockParticleOption(of(type), Blocks.state(block));
            case ItemStack item -> new ItemParticleOption(of(type), CraftItemStack.asTemplate(item));
            case Particle.DustTransition dust -> new DustColorTransitionOptions(dust.getColor().asRGB(),
                    dust.getToColor().asRGB(), dust.getSize());
            case Particle.DustOptions dust -> new DustParticleOptions(dust.getColor().asRGB(), dust.getSize());
            case Color color -> ColorParticleOption.create(of(type), color.asARGB());
            case Particle.Spell spell -> SpellParticleOption.create(of(type), spell.getColor().asRGB(), spell.getPower());
            case Particle.Trail trail -> new TrailParticleOption(new Vec3(trail.getTarget().getX(),
                    trail.getTarget().getY(), trail.getTarget().getZ()), trail.getColor().asARGB(), trail.getDuration());
            case Particle.Geyser geyser -> new GeyserParticleOptions(of(type), geyser.getWaterBlocks());
            case Particle.GeyserBase geyser -> new GeyserBaseParticleOptions(of(type), geyser.getWaterBlocks(),
                    geyser.getBurstImpulse());
            case Vibration vibration -> vibration(vibration);
            case Integer delay -> new ShriekParticleOption(delay);
            case Float value -> switch (particle) {
                case SCULK_CHARGE -> new SculkChargeParticleOptions(value);
                case BUBBLE_COLUMN_UP -> new BubbleColumnUpParticleOptions(value);
                case CURRENT_DOWN -> new WaterCurrentDownParticleOptions(value);
                default -> PowerParticleOption.create(of(type), value);
            };
            default -> throw new IllegalArgumentException("Magnetite does not know " + particle + " data yet");
        };
    }

    private static ParticleOptions vibration(Vibration vibration) {
        Location to = switch (vibration.getDestination()) {
            case Vibration.Destination.BlockDestination block -> block.getLocation();
            case Vibration.Destination.EntityDestination entity -> entity.getEntity().getLocation();
            default -> throw new IllegalArgumentException("Unknown vibration destination");
        };
        BlockPos at = BlockPos.containing(to.getX(), to.getY(), to.getZ());
        return new VibrationParticleOption(new BlockPositionSource(at), vibration.getArrivalTime());
    }

    // The options class follows from the data type the particle names.
    @SuppressWarnings("unchecked")
    private static <T extends ParticleOptions> ParticleType<T> of(ParticleType<?> type) {
        return (ParticleType<T>) type;
    }
}
