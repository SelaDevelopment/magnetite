package dev.magnetite.oracle.tools;

import dev.magnetite.extractor.VanillaContext;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import net.minecraft.core.Holder;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.densityfunction.DensityBuffer;
import net.minecraft.world.level.levelgen.densityfunction.DensityFunction;
import net.minecraft.world.level.levelgen.densityfunction.DensitySampler;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.synth.NormalNoise;

/** Dumps compiled density function samples for bit-exact comparison. */
public final class DensityDump {
    private static final int[][] VOLS = {
        {5, 7, 4, -20, -30, 13, 1, 1, 1},
        {3, 5, 3, -16, -64, 32, 4, 8, 4},
        {4, 1, 4, 0, 0, 0, 4, 1, 4}
    };

    private DensityDump() {}

    private static DensityVolume vol(int[] v) {
        return new DensityVolume(v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7], v[8]);
    }

    private static int[] point(int i) {
        long x = ((i * 7919L + 13) % 4001) - 2000;
        long y = ((i * 104729L + 5) % 384) - 64;
        long z = ((i * 15485863L + 7) % 4001) - 2000;
        return new int[] {(int) x, (int) y, (int) z};
    }

    /** Entry point. */
    public static void run(String[] args) throws Exception {
        StringBuilder sb = new StringBuilder();
        try (VanillaContext ctx = VanillaContext.load()) {
            RegistryAccess access = ctx.registries().compositeAccess();
            HolderLookup.RegistryLookup<NormalNoise> noises = access.lookupOrThrow(Registries.NOISE);
            HolderLookup.RegistryLookup<NoiseGeneratorSettings> settingsLookup = access.lookupOrThrow(Registries.NOISE_SETTINGS);
            HolderLookup.RegistryLookup<DensityFunction> dfs = access.lookupOrThrow(Registries.DENSITY_FUNCTION);
            List<Holder.Reference<DensityFunction>> entries = new ArrayList<>(dfs.listElements().toList());
            entries.sort(Comparator.comparing(h -> h.key().identifier().toString()));
            DumpUtil.log("density functions: " + entries.size());
            for (long seed : DumpUtil.SEEDS) {
                for (String sname : new String[] {"overworld", "nether", "end"}) {
                    NoiseGeneratorSettings settings = settingsLookup
                        .getOrThrow(ResourceKey.create(Registries.NOISE_SETTINGS, Identifier.withDefaultNamespace(sname)))
                        .value();
                    RandomState rs = RandomState.createForTesting(noises, seed, settings);
                    for (Holder.Reference<DensityFunction> entry : entries) {
                        String id = entry.key().identifier().toString();
                        String group = id.startsWith("minecraft:nether/") ? "nether" : id.startsWith("minecraft:end/") ? "end" : "overworld";
                        if (!group.equals(sname)) {
                            continue;
                        }
                        DensitySampler sampler;
                        try {
                            sampler = rs.getSampler(entry.value());
                        } catch (Throwable t) {
                            DumpUtil.log("skip " + sname + " " + seed + " " + id + " (compile): " + t);
                            continue;
                        }
                        points(sb, sname, seed, id, sampler);
                        volumes(sb, sname, seed, id, sampler);
                        cachedPoints(sb, sname, seed, id, sampler);
                    }
                }
            }
        }
        DumpUtil.write("density.txt", sb);
    }

    private static void points(StringBuilder sb, String sname, long seed, String id, DensitySampler sampler) {
        try {
            StringBuilder t = new StringBuilder();
            for (int i = 0; i < 24; i++) {
                int[] p = point(i);
                float f = sampler.sampleValue(SamplerContext.EMPTY_UNCACHED, p[0], p[1], p[2]);
                t.append("df_point ").append(sname).append(' ').append(seed).append(' ').append(id).append(' ').append(p[0])
                    .append(' ').append(p[1]).append(' ').append(p[2]).append(' ').append(DumpUtil.floatBits(f)).append('\n');
            }
            sb.append(t);
        } catch (Throwable t) {
            DumpUtil.log("skip points " + sname + " " + seed + " " + id + ": " + t);
        }
    }

    private static void volumes(StringBuilder sb, String sname, long seed, String id, DensitySampler sampler) {
        for (int[] v : VOLS) {
            for (String mode : new String[] {"uncached", "cached"}) {
                try {
                    DensityVolume volume = vol(v);
                    SamplerContext c = mode.equals("cached")
                        ? SamplerContext.builder().enableCaches().build()
                        : SamplerContext.EMPTY_UNCACHED;
                    DensityBuffer buf = DensityBuffer.createUnpooled(volume.size());
                    sampler.sampleVolume(c, buf, volume);
                    StringBuilder t = new StringBuilder();
                    t.append("df_vol ").append(sname).append(' ').append(seed).append(' ').append(id).append(' ').append(mode);
                    for (int i : v) {
                        t.append(' ').append(i);
                    }
                    t.append(' ').append(volume.size());
                    for (int i = 0; i < volume.size(); i++) {
                        t.append(' ').append(DumpUtil.floatBits(buf.get(i)));
                    }
                    sb.append(t).append('\n');
                } catch (Throwable t) {
                    DumpUtil.log("skip vol " + sname + " " + seed + " " + id + " " + mode + " " + v[0] + "x" + v[1] + "x"
                        + v[2] + ": " + t);
                }
            }
        }
    }

    private static void cachedPoints(StringBuilder sb, String sname, long seed, String id, DensitySampler sampler) {
        try {
            SamplerContext c = SamplerContext.builder().enableCaches().build();
            DensityVolume volume = vol(VOLS[0]);
            sampler.sampleVolume(c, DensityBuffer.createUnpooled(volume.size()), volume);
            StringBuilder t = new StringBuilder();
            t.append("df_cached_points ").append(sname).append(' ').append(seed).append(' ').append(id).append(" 48");
            for (int shift = 0; shift < 2; shift++) {
                for (int i = 0; i < 24; i++) {
                    int[] p = point(i);
                    t.append(' ').append(DumpUtil.floatBits(sampler.sampleValue(c, p[0] + shift, p[1], p[2])));
                }
            }
            sb.append(t).append('\n');
        } catch (Throwable t) {
            DumpUtil.log("skip cached_points " + sname + " " + seed + " " + id + ": " + t);
        }
    }
}
