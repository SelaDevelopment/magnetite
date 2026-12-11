package dev.magnetite.oracle.tools;

import net.minecraft.util.Mth;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.levelgen.LegacyRandomSource;
import net.minecraft.world.level.levelgen.PositionalRandomFactory;
import net.minecraft.world.level.levelgen.RandomSupport;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;

/** Dumps random source output for bit-exact comparison. */
public final class RandomDump {
    private static final long[] SEEDS = {
        0L, 1L, 12345L, -1L, Long.MAX_VALUE, Long.MIN_VALUE, 8682522807148012L, -7242911342975122821L
    };
    private static final String[] KINDS = {
        "long", "int", "bound7", "bound100", "bound1000000007", "double", "float", "gaussian", "boolean", "skip17292long"
    };
    private static final int[][] POINTS = {{0, 0, 0}, {1, 2, 3}, {-5, 70, 12345}, {100000, -64, -99999}, {16, 16, 16}};
    private static final String[] NAMES = {
        "minecraft:terrain", "minecraft:offset", "octave_-7", "octave_0", "minecraft:aquifer", "minecraft:nether/temperature"
    };
    private static final long[] FROM_SEEDS = {0L, 77L, -123456789012L};

    private RandomDump() {}

    private interface Factory {
        RandomSource make(long seed);
    }

    private static long draw(RandomSource r, String kind) {
        return switch (kind) {
            case "long", "skip17292long" -> r.nextLong();
            case "int" -> r.nextInt();
            case "bound7" -> r.nextInt(7);
            case "bound100" -> r.nextInt(100);
            case "bound1000000007" -> r.nextInt(1000000007);
            case "double" -> DumpUtil.doubleBits(r.nextDouble());
            case "gaussian" -> DumpUtil.doubleBits(r.nextGaussian());
            case "float" -> DumpUtil.floatBits(r.nextFloat());
            case "boolean" -> r.nextBoolean() ? 1 : 0;
            default -> throw new IllegalArgumentException(kind);
        };
    }

    private static void seq(StringBuilder sb, String prefix, Factory f) {
        for (long s : SEEDS) {
            for (String kind : KINDS) {
                RandomSource r = f.make(s);
                if (kind.equals("skip17292long")) {
                    r.consumeCount(17292);
                }
                int n = kind.equals("gaussian") || kind.equals("boolean") ? 8 : 16;
                sb.append(prefix).append("_seq ").append(s).append(' ').append(kind).append(' ').append(n);
                for (int i = 0; i < n; i++) {
                    sb.append(' ').append(draw(r, kind));
                }
                sb.append('\n');
            }
        }
    }

    private static void factories(StringBuilder sb, String prefix, Factory f) {
        for (long s : SEEDS) {
            for (int[] p : POINTS) {
                RandomSource r = f.make(s).forkPositional().at(p[0], p[1], p[2]);
                sb.append(prefix).append("_at ").append(s).append(' ').append(p[0]).append(' ').append(p[1]).append(' ')
                    .append(p[2]).append(' ').append(r.nextLong()).append(' ').append(r.nextLong()).append('\n');
            }
            for (String name : NAMES) {
                RandomSource r = f.make(s).forkPositional().fromHashOf(name);
                sb.append(prefix).append("_hash ").append(s).append(' ').append(name).append(' ').append(r.nextLong())
                    .append(' ').append(r.nextLong()).append('\n');
            }
            for (long v : FROM_SEEDS) {
                PositionalRandomFactory pf = f.make(s).forkPositional();
                sb.append(prefix).append("_fromseed ").append(s).append(' ').append(v).append(' ')
                    .append(pf.fromSeed(v).nextLong()).append('\n');
            }
            RandomSource r = f.make(s).fork();
            sb.append(prefix).append("_fork ").append(s).append(' ').append(r.nextLong()).append(' ').append(r.nextLong())
                .append(' ').append(r.nextLong()).append('\n');
        }
    }

    /** Entry point. */
    @SuppressWarnings("deprecation")
    public static void run(String[] args) throws Exception {
        StringBuilder sb = new StringBuilder();
        seq(sb, "xoro", XoroshiroRandomSource::new);
        seq(sb, "legacy", LegacyRandomSource::new);
        factories(sb, "xoro", XoroshiroRandomSource::new);
        factories(sb, "legacy", LegacyRandomSource::new);

        long[] mixIn = {0L, 1L, -1L, 2L, 42L, 0x123456789ABCDEFL};
        for (long v : mixIn) {
            sb.append("mix ").append(v).append(' ').append(RandomSupport.mixStafford13(v)).append('\n');
        }
        for (long s : SEEDS) {
            sb.append("mix ").append(s).append(' ').append(RandomSupport.mixStafford13(s)).append('\n');
            RandomSupport.Seed128bit a = RandomSupport.upgradeSeedTo128bit(s);
            sb.append("upgrade ").append(s).append(' ').append(a.seedLo()).append(' ').append(a.seedHi()).append('\n');
            RandomSupport.Seed128bit b = RandomSupport.upgradeSeedTo128bitUnmixed(s);
            sb.append("upgrade_unmixed ").append(s).append(' ').append(b.seedLo()).append(' ').append(b.seedHi()).append('\n');
        }
        for (String name : NAMES) {
            RandomSupport.Seed128bit h = RandomSupport.seedFromHashOf(name);
            sb.append("seed_hash ").append(name).append(' ').append(h.seedLo()).append(' ').append(h.seedHi()).append('\n');
        }
        for (int[] p : POINTS) {
            sb.append("mth_seed ").append(p[0]).append(' ').append(p[1]).append(' ').append(p[2]).append(' ')
                .append(Mth.getSeed(p[0], p[1], p[2])).append('\n');
        }

        int[][] ab = {{0, 0}, {1, -1}, {-37, 52}, {100000, -100000}};
        for (String algo : new String[] {"legacy", "xoro"}) {
            for (long s : SEEDS) {
                for (int[] p : ab) {
                    wgr(sb, algo, "decoration", s, p, 0);
                    wgr(sb, algo, "large", s, p, 0);
                    wgr(sb, algo, "feature", s, p, 0);
                    for (int c : new int[] {0, 10001, 30000}) {
                        wgr(sb, algo, "salt", s, p, c);
                    }
                }
            }
        }
        DumpUtil.write("random.txt", sb);
    }

    private static void wgr(StringBuilder sb, String algo, String kind, long s, int[] p, int c) {
        WorldgenRandom w = new WorldgenRandom(algo.equals("legacy") ? new LegacyRandomSource(0) : new XoroshiroRandomSource(0));
        long x = 0;
        switch (kind) {
            case "decoration" -> x = w.setDecorationSeed(s, p[0], p[1]);
            case "large" -> w.setLargeFeatureSeed(s, p[0], p[1]);
            case "feature" -> w.setFeatureSeed(s, p[0], p[1]);
            default -> {
                w.setLargeFeatureWithSalt(s, p[0], p[1], c);
                x = c;
            }
        }
        sb.append("wgr_").append(algo).append(' ').append(kind).append(' ').append(s).append(' ').append(p[0]).append(' ')
            .append(p[1]).append(' ').append(x).append(' ').append(w.nextLong()).append(' ').append(w.nextInt(13)).append(' ')
            .append(w.nextInt(16)).append(' ').append(DumpUtil.doubleBits(w.nextDouble())).append('\n');
    }
}
