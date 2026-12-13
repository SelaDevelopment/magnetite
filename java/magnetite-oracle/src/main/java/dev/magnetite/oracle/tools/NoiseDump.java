package dev.magnetite.oracle.tools;

import dev.magnetite.extractor.VanillaContext;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import net.minecraft.core.HolderGetter;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.levelgen.LegacyRandomSource;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.densityfunction.DensityBuffer;
import net.minecraft.world.level.levelgen.densityfunction.DensitySampler;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.synth.BlendedNoise;
import net.minecraft.world.level.levelgen.synth.Noise;
import net.minecraft.world.level.levelgen.synth.NormalNoise;
import net.minecraft.world.level.levelgen.synth.PerlinNoise;
import net.minecraft.world.level.levelgen.synth.SimplexNoise;
import net.minecraft.world.level.levelgen.synth.SmearedPerlinNoise;

/** Dumps noise sampler values for bit-exact comparison. */
public final class NoiseDump {
    private static final double BIG = 3.3554432E7;
    private static final double[][] POINTS = {
        {0, 0, 0},
        {1.5, -20.25, 3.75},
        {-333.3, 64, 777.7},
        {12345.678, -64, -87654.321},
        {16, 8, 16},
        {0.1, 0.2, 0.3},
        {100000.5, 300, -100000.5},
        {BIG + 5, 10, -BIG - 7}
    };
    private static final long[] RSEEDS = {0L, 1L, 12345L, -7242911342975122821L};
    private static final String[] VOL_KEYS = {
        "minecraft:continentalness", "minecraft:cave_cheese", "minecraft:aquifer_barrier", "minecraft:ridge", "minecraft:jagged"
    };
    private static final int[][] VOLS = {
        {5, 6, 4, -7, -20, 13, 1, 1, 1},
        {3, 4, 3, -16, -64, 32, 4, 8, 4}
    };

    private NoiseDump() {}

    private static DensityVolume vol(int[] v) {
        return new DensityVolume(v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7], v[8]);
    }

    private static void volHeader(StringBuilder sb, int[] v) {
        for (int i : v) {
            sb.append(' ').append(i);
        }
    }

    private static void values(StringBuilder sb, DensityBuffer buf, int n) {
        sb.append(' ').append(n);
        for (int i = 0; i < n; i++) {
            sb.append(' ').append(DumpUtil.floatBits(buf.get(i)));
        }
        sb.append('\n');
    }

    /** Entry point. */
    @SuppressWarnings("deprecation")
    public static void run(String[] args) throws Exception {
        StringBuilder sb = new StringBuilder();
        try (VanillaContext ctx = VanillaContext.load()) {
            RegistryAccess access = ctx.registries().compositeAccess();
            HolderLookup.RegistryLookup<NormalNoise> noises = access.lookupOrThrow(Registries.NOISE);
            HolderLookup.RegistryLookup<NoiseGeneratorSettings> settingsLookup = access.lookupOrThrow(Registries.NOISE_SETTINGS);
            List<ResourceKey<NormalNoise>> keys = new ArrayList<>(noises.listElementIds().toList());
            keys.sort(Comparator.comparing(k -> k.identifier().toString()));
            HolderGetter<NormalNoise> getter = noises;
            for (String sname : new String[] {"overworld", "nether", "end"}) {
                NoiseGeneratorSettings settings = settingsLookup
                    .getOrThrow(ResourceKey.create(Registries.NOISE_SETTINGS, Identifier.withDefaultNamespace(sname)))
                    .value();
                for (long seed : DumpUtil.SEEDS) {
                    RandomState rs = RandomState.createForTesting(getter, seed, settings);
                    for (ResourceKey<NormalNoise> key : keys) {
                        Noise noise = rs.getOrCreateNoise(key);
                        String id = key.identifier().toString();
                        for (double[] p : POINTS) {
                            sb.append("normal ").append(sname).append(' ').append(seed).append(' ').append(id).append(' ')
                                .append(DumpUtil.doubleBits(p[0])).append(' ').append(DumpUtil.doubleBits(p[1])).append(' ')
                                .append(DumpUtil.doubleBits(p[2])).append(' ').append(DumpUtil.floatBits(noise.get(p[0], p[1], p[2])))
                                .append('\n');
                        }
                        if (sname.equals("overworld")) {
                            for (String vk : VOL_KEYS) {
                                if (!vk.equals(id)) {
                                    continue;
                                }
                                for (int[] v : VOLS) {
                                    DensityVolume volume = vol(v);
                                    DensityBuffer buf = DensityBuffer.createUnpooled(volume.size());
                                    buf.fill(0.0F);
                                    noise.addToVolume(buf, volume, 1.0, 0.5, 1.0F);
                                    sb.append("normal_vol ").append(sname).append(' ').append(seed).append(' ').append(id);
                                    volHeader(sb, v);
                                    sb.append(' ').append(DumpUtil.doubleBits(1.0)).append(' ').append(DumpUtil.doubleBits(0.5)).append(' ')
                                        .append(DumpUtil.floatBits(1.0F));
                                    values(sb, buf, volume.size());
                                }
                            }
                        }
                    }
                }
            }
        }

        for (long s : RSEEDS) {
            for (double[] p : POINTS) {
                String pt = DumpUtil.doubleBits(p[0]) + " " + DumpUtil.doubleBits(p[1]) + " " + DumpUtil.doubleBits(p[2]);
                String pt2 = DumpUtil.doubleBits(p[0]) + " " + DumpUtil.doubleBits(p[1]);
                sb.append("perlin ").append(s).append(' ').append(pt).append(' ')
                    .append(DumpUtil.floatBits(new PerlinNoise(new XoroshiroRandomSource(s)).get(p[0], p[1], p[2]))).append('\n');
                sb.append("perlin_legacy ").append(s).append(' ').append(pt).append(' ')
                    .append(DumpUtil.floatBits(new PerlinNoise(new LegacyRandomSource(s)).get(p[0], p[1], p[2]))).append('\n');
                for (double fudge : new double[] {1.0, 8.0, 0.5}) {
                    sb.append("smeared ").append(s).append(' ').append(DumpUtil.doubleBits(fudge)).append(' ').append(pt).append(' ')
                        .append(DumpUtil.floatBits(new SmearedPerlinNoise(new XoroshiroRandomSource(s), fudge).get(p[0], p[1], p[2])))
                        .append('\n');
                }
                sb.append("simplex3 ").append(s).append(' ').append(pt).append(' ')
                    .append(DumpUtil.floatBits(new SimplexNoise(new XoroshiroRandomSource(s)).get(p[0], p[1], p[2]))).append('\n');
                sb.append("simplex3_nooffset ").append(s).append(' ').append(pt).append(' ')
                    .append(DumpUtil.floatBits(new SimplexNoise(new XoroshiroRandomSource(s), true).get(p[0], p[1], p[2]))).append('\n');
                sb.append("simplex3_legacy ").append(s).append(' ').append(pt).append(' ')
                    .append(DumpUtil.floatBits(new SimplexNoise(new LegacyRandomSource(s)).get(p[0], p[1], p[2]))).append('\n');
                sb.append("simplex2 ").append(s).append(' ').append(pt2).append(' ')
                    .append(DumpUtil.floatBits(new SimplexNoise(new XoroshiroRandomSource(s)).get(p[0], p[1]))).append('\n');
                sb.append("simplex2_nooffset ").append(s).append(' ').append(pt2).append(' ')
                    .append(DumpUtil.floatBits(new SimplexNoise(new XoroshiroRandomSource(s), true).get(p[0], p[1]))).append('\n');
                sb.append("simplex2_legacy ").append(s).append(' ').append(pt2).append(' ')
                    .append(DumpUtil.floatBits(new SimplexNoise(new LegacyRandomSource(s)).get(p[0], p[1]))).append('\n');
            }
        }

        BlendedNoise blended = new BlendedNoise(0.25, 0.125, 80.0, 160.0, 8.0);
        int[][] bpts = {{0, 0, 0}, {3, -20, 7}, {-100, 64, 250}, {1000, 200, -1000}};
        for (long s : RSEEDS) {
            for (String kind : new String[] {"xoro", "legacy"}) {
                DensitySampler sampler = blended.compileSampler(newRandom(kind, s));
                for (int[] p : bpts) {
                    sb.append("blended ").append(s).append(' ').append(kind).append(' ').append(p[0]).append(' ')
                        .append(p[1]).append(' ').append(p[2]).append(' ')
                        .append(DumpUtil.floatBits(sampler.sampleValue(SamplerContext.EMPTY_UNCACHED, p[0], p[1], p[2]))).append('\n');
                }
                DensityVolume volume = vol(VOLS[0]);
                DensityBuffer buf = DensityBuffer.createUnpooled(volume.size());
                DensitySampler vs = blended.compileSampler(newRandom(kind, s));
                vs.sampleVolume(SamplerContext.EMPTY_UNCACHED, buf, volume);
                sb.append("blended_vol ").append(s).append(' ').append(kind);
                values(sb, buf, volume.size());
            }
        }
        DumpUtil.write("noise.txt", sb);
    }

    private static RandomSource newRandom(String kind, long s) {
        return kind.equals("xoro") ? new XoroshiroRandomSource(s) : new LegacyRandomSource(s);
    }
}
