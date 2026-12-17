package dev.magnetite.oracle.tools;

import dev.magnetite.extractor.FactLevel;
import dev.magnetite.extractor.VanillaContext;
import java.lang.reflect.Field;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Random;
import java.util.Set;
import java.util.function.BooleanSupplier;
import net.minecraft.core.BlockPos;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.SectionPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityFluidInteraction;
import net.minecraft.world.entity.EntitySpawnReason;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.Mob;
import net.minecraft.world.entity.ai.navigation.PathNavigation;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.ChunkSource;
import net.minecraft.world.level.chunk.LevelChunk;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.lighting.LevelLightEngine;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.level.pathfinder.Node;
import net.minecraft.world.level.pathfinder.Path;

/** Plans vanilla paths through random worlds and dumps them. */
public final class PathDump {
    private static final int WORLDS = 80;
    private static final int MOBS = 60;
    // Half the width of the part of a world that is not flat.
    private static final int REACH = 24;
    private static final String[] COMMON = {
        "stone", "stone", "oak_leaves", "oak_fence", "cobblestone_wall", "oak_fence_gate", "oak_slab", "oak_stairs",
        "white_carpet", "oak_door", "iron_door", "oak_trapdoor", "water", "lava", "fire", "soul_fire", "cactus",
        "magma_block", "soul_sand", "honey_block", "powder_snow", "rail", "lava_cauldron", "sweet_berry_bush",
        "lily_pad", "campfire", "snow", "ladder", "short_grass", "cocoa", "wither_rose", "farmland", "dirt_path",
        "big_dripleaf", "azalea", "glass_pane", "cobweb", "chest", "cake", "flower_pot", "open_eyeblossom", "pale_hanging_moss",
    };

    private PathDump() {}

    /** Entry point. */
    public static void run(String[] args) throws Exception {
        StringBuilder sb = new StringBuilder();
        Field fluids = Entity.class.getDeclaredField("fluidInteraction");
        fluids.setAccessible(true);
        try (VanillaContext ctx = VanillaContext.load()) {
            List<EntityType<?>> mobs = new ArrayList<>();
            for (EntityType<?> type : BuiltInRegistries.ENTITY_TYPE) {
                if (type.create(new BlockLevel(ctx.registries().compositeAccess()), EntitySpawnReason.LOAD) instanceof Mob) {
                    mobs.add(type);
                }
            }
            for (int w = 0; w < WORLDS; w++) {
                Random random = new Random(w);
                BlockLevel level = new BlockLevel(ctx.registries().compositeAccess());
                level.fill(random, 0.05 + 0.3 * random.nextDouble());
                level.write(sb);
                for (int i = 0; i < MOBS; i++) {
                    Mob mob = (Mob) mobs.get(random.nextInt(mobs.size())).create(level, EntitySpawnReason.LOAD);
                    plan(sb, level, mob, random, (EntityFluidInteraction) fluids.get(mob));
                }
            }
        }
        DumpUtil.write("paths.txt", sb);
    }

    // Writes one mob with its wish and the path it plans.
    private static void plan(StringBuilder sb, BlockLevel level, Mob mob, Random random, EntityFluidInteraction fluids) {
        BlockPos at = level.stand(random);
        mob.setPos(at.getX() + 0.5, at.getY(), at.getZ() + 0.5);
        mob.setOnGround(true);
        mob.getRandom().setSeed(7);
        fluids.update(mob, true);
        PathNavigation navigation = mob.getNavigation();
        boolean floats = random.nextBoolean();
        boolean opens = random.nextInt(4) == 0;
        boolean passes = random.nextInt(4) != 0;
        navigation.setCanFloat(floats);
        navigation.getNodeEvaluator().setCanOpenDoors(opens);
        navigation.getNodeEvaluator().setCanPassDoors(passes);
        float effort = random.nextInt(5) == 0 ? 10.0F : 1.0F;
        navigation.setMaxVisitedNodesMultiplier(effort);
        BlockPos to = at.offset(random.nextInt(21) - 10, random.nextInt(8) - 3, random.nextInt(21) - 10);
        int reach = random.nextInt(3);
        sb.append("mob ").append(BuiltInRegistries.ENTITY_TYPE.getKey(mob.getType())).append(' ').append(words(at)).append(' ')
            .append(flag(mob.isInWater())).append(' ').append(flag(mob.isInLava())).append(' ').append(flag(floats)).append(' ').append(flag(opens)).append(' ').append(flag(passes))
            .append(' ').append((int) effort).append(' ').append(words(to)).append(' ').append(reach);
        Path path = navigation.createPath(to, reach);
        if (path == null) {
            sb.append(" none\n");
            return;
        }
        sb.append(' ').append(flag(path.canReach())).append(' ').append(words(path.getTarget()));
        for (int i = 0; i < path.getNodeCount(); i++) {
            Node node = path.getNode(i);
            sb.append(' ').append(words(node.asBlockPos())).append(' ').append(node.type.ordinal());
        }
        sb.append('\n');
    }

    private static int flag(boolean on) {
        return on ? 1 : 0;
    }

    private static String words(BlockPos p) {
        return p.getX() + " " + p.getY() + " " + p.getZ();
    }

    /** A flat level with some random blocks. */
    private static final class BlockLevel extends FactLevel {
        private final Map<Long, LevelChunk> chunks = new HashMap<>();
        private final Map<BlockPos, BlockState> placed = new HashMap<>();
        private final ChunkSource source = new Chunks(this);

        BlockLevel(RegistryAccess registries) {
            super(registries);
        }

        LevelChunk chunkAt(int x, int z) {
            LevelChunk known = chunks.get(DumpUtil.chunkKey(x, z));
            if (known != null) {
                return known;
            }
            LevelChunk chunk = new LevelChunk(this, new ChunkPos(x, z));
            chunks.put(DumpUtil.chunkKey(x, z), chunk);
            for (BlockPos p : BlockPos.betweenClosed(0, -16, 0, 15, -1, 15)) {
                put(chunk, p, Blocks.STONE.defaultBlockState());
            }
            return chunk;
        }

        private static void put(LevelChunk chunk, BlockPos p, BlockState state) {
            chunk.getSection(chunk.getSectionIndex(p.getY())).setBlockState(p.getX() & 15, p.getY() & 15, p.getZ() & 15, state, false);
        }

        private void place(BlockPos p, BlockState state) {
            put(chunkAt(SectionPos.blockToSectionCoord(p.getX()), SectionPos.blockToSectionCoord(p.getZ())), p, state);
            placed.put(p.immutable(), state);
        }

        void fill(Random random, double density) {
            for (int x = -REACH; x < REACH; x += 4) {
                for (int z = -REACH; z < REACH; z += 4) {
                    patch(random, x, z);
                }
            }
            for (int x = -REACH; x < REACH; x++) {
                for (int z = -REACH; z < REACH; z++) {
                    int y = top(x, z);
                    for (int up = 0; up < 4; up++) {
                        if (random.nextDouble() < density / (1 + up)) {
                            place(new BlockPos(x, y + up, z), any(random));
                        }
                    }
                }
            }
        }

        // Raises or floods a patch of the ground.
        private void patch(Random random, int x, int z) {
            int kind = random.nextInt(8);
            BlockState fluid = kind == 0 ? Blocks.LAVA.defaultBlockState() : Blocks.WATER.defaultBlockState();
            int height = kind == 3 ? 2 : kind == 4 ? 1 : 0;
            for (BlockPos p : BlockPos.betweenClosed(x, -3, z, x + 3, -1, z + 3)) {
                if (kind < 3) {
                    place(p, fluid);
                }
            }
            for (BlockPos p : BlockPos.betweenClosed(x, 0, z, x + 3, 1, z + 3)) {
                if (p.getY() < height) {
                    place(p, Blocks.STONE.defaultBlockState());
                }
            }
        }

        private static BlockState any(Random random) {
            Block block = random.nextInt(4) == 0 ? BuiltInRegistries.BLOCK.byId(random.nextInt(BuiltInRegistries.BLOCK.size()))
                : BuiltInRegistries.BLOCK.getValue(Identifier.withDefaultNamespace(COMMON[random.nextInt(COMMON.length)]));
            List<BlockState> states = block.getStateDefinition().getPossibleStates();
            return states.get(random.nextInt(states.size()));
        }

        // The height above the highest block of the ground.
        private int top(int x, int z) {
            int y = -1;
            while (getBlockState(new BlockPos(x, y + 1, z)).is(Blocks.STONE)) {
                y++;
            }
            return y + 1;
        }

        // A place where a mob stands or swims.
        BlockPos stand(Random random) {
            int x = random.nextInt(17) - 8;
            int z = random.nextInt(17) - 8;
            int y = top(x, z);
            if (getBlockState(new BlockPos(x, -1, z)).is(Blocks.WATER)) {
                y = -1 - random.nextInt(3);
            }
            while (getBlockState(new BlockPos(x, y, z)).isSuffocating(this, new BlockPos(x, y, z))) {
                y++;
            }
            return new BlockPos(x, y, z);
        }

        void write(StringBuilder sb) {
            sb.append("world");
            Set<BlockPos> all = new HashSet<>(placed.keySet());
            all.forEach(p -> sb.append(' ').append(words(p)).append(' ').append(Block.getId(placed.get(p))));
            sb.append('\n');
        }

        @Override
        public ChunkSource getChunkSource() {
            return source;
        }

        @Override
        public BlockState getBlockState(BlockPos pos) {
            return isOutsideBuildHeight(pos) ? Blocks.VOID_AIR.defaultBlockState()
                : chunkAt(SectionPos.blockToSectionCoord(pos.getX()), SectionPos.blockToSectionCoord(pos.getZ())).getBlockState(pos);
        }

        @Override
        public FluidState getFluidState(BlockPos pos) {
            return getBlockState(pos).getFluidState();
        }
    }

    /** Hands out the chunks of a level. */
    private static final class Chunks extends ChunkSource {
        private final BlockLevel level;

        Chunks(BlockLevel level) {
            this.level = level;
        }

        @Override
        public LevelChunk getChunk(int x, int z, ChunkStatus status, boolean load) {
            return level.chunkAt(x, z);
        }

        @Override
        public void tick(BooleanSupplier haveTime, boolean tickChunks) {}

        @Override
        public String gatherStats() {
            return "";
        }

        @Override
        public int getLoadedChunksCount() {
            return 0;
        }

        @Override
        public LevelLightEngine getLightEngine() {
            throw new UnsupportedOperationException();
        }

        @Override
        public BlockGetter getLevel() {
            return level;
        }
    }
}
