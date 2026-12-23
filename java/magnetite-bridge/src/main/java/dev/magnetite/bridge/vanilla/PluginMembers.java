package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.ServerThread;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.lang.invoke.VarHandle;
import java.util.AbstractList;
import java.util.ArrayList;
import java.util.Collections;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Set;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.component.DataComponentPatch;
import net.minecraft.core.component.PatchedDataComponentMap;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.network.protocol.common.custom.DiscardedPayload;
import net.minecraft.network.protocol.game.ClientboundSetEntityDataPacket;
import net.minecraft.network.protocol.game.ClientboundSetPlayerTeamPacket;
import net.minecraft.network.syncher.EntityDataAccessor;
import net.minecraft.network.syncher.SynchedEntityData;
import net.minecraft.resources.Identifier;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerChunkCache;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.util.RandomSource;
import net.minecraft.util.valueproviders.IntProvider;
import net.minecraft.world.Container;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.damagesource.DamageSource;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.animal.feline.Cat;
import net.minecraft.world.entity.animal.fox.Fox;
import net.minecraft.world.entity.animal.parrot.Parrot;
import net.minecraft.world.entity.animal.wolf.Wolf;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.crafting.Ingredient;
import net.minecraft.world.item.crafting.RecipeHolder;
import net.minecraft.world.item.crafting.RecipeManager;
import net.minecraft.world.item.enchantment.EnchantmentHelper;
import net.minecraft.world.level.LevelAccessor;
import net.minecraft.world.level.ServerLevelAccessor;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.DropExperienceBlock;
import net.minecraft.world.level.block.SculkCatalystBlock;
import net.minecraft.world.level.block.SculkSensorBlock;
import net.minecraft.world.level.block.SculkShriekerBlock;
import net.minecraft.world.level.block.SpawnerBlock;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.LevelChunk;
import net.minecraft.world.level.chunk.PalettedContainer;
import net.minecraft.world.level.gamerules.GameRule;
import net.minecraft.world.level.gamerules.GameRules;
import net.minecraft.world.level.material.FluidState;
import org.bukkit.craftbukkit.CraftWorld;
import org.bukkit.craftbukkit.entity.CraftEntity;
import org.bukkit.craftbukkit.entity.CraftHumanEntity;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.jspecify.annotations.Nullable;

/** Answers for the members Paper gives to Minecraft's classes. */
public final class PluginMembers {

    private static final int CELL = 4;
    private static final int CELL_MASK = CELL - 1;
    private static final int CELL_BITS = 2;
    private static final int SCULK = 5;
    private static final int SPAWNER = 15;
    private static final int JOIN = 3;
    private static final int LEAVE = 4;

    private PluginMembers() {
    }

    /** The added fields. */
    private static final class Fields {

        static final VarHandle DATA;

        static {
            try {
                DATA = MethodHandles.privateLookupIn(DiscardedPayload.class, MethodHandles.lookup())
                        .findVarHandle(DiscardedPayload.class, "data", byte[].class);
            } catch (ReflectiveOperationException e) {
                throw new ExceptionInInitializerError(e);
            }
        }
    }

    /** The stacks of a container from one slot on. */
    private static final class Stacks extends AbstractList<ItemStack> {

        private final Container container;
        private final int first;
        private final int count;

        Stacks(Container container, int first, int count) {
            this.container = container;
            this.first = first;
            this.count = count;
        }

        @Override
        public ItemStack get(int index) {
            return container.getItem(first + index);
        }

        @Override
        public ItemStack set(int index, ItemStack stack) {
            ItemStack before = get(index);
            container.setItem(first + index, stack);
            return before;
        }

        @Override
        public int size() {
            return count;
        }
    }

    // Containers

    /** Returns the stacks of a container. */
    public static List<ItemStack> getContents(Container container) {
        return new Stacks(container, 0, container.getContainerSize());
    }

    /** Returns the armor of an inventory from the boots to the helmet. */
    public static List<ItemStack> getArmorContents(Inventory inventory) {
        return new Stacks(inventory, Inventory.INVENTORY_SIZE, CELL);
    }

    /** Tells the containers of two menus that a viewer went from one to the other. */
    public static void transferTo(AbstractContainerMenu from, AbstractContainerMenu to, CraftHumanEntity viewer) {
        containers(from).forEach(container -> Viewers.close(container, viewer));
        containers(to).forEach(container -> Viewers.open(container, viewer));
    }

    // A menu that Rust runs has no slots here.
    private static Set<Container> containers(AbstractContainerMenu menu) {
        Set<Container> found = Collections.newSetFromMap(new IdentityHashMap<>());
        if (menu.slots != null) {
            menu.slots.forEach(slot -> found.add(slot.container));
        }
        return found;
    }

    /** The viewer methods containers get when they load. */
    private static final class Viewers {

        private static final MethodHandle OPEN = find("onOpen");
        private static final MethodHandle CLOSE = find("onClose");

        private static MethodHandle find(String name) {
            try {
                return MethodHandles.publicLookup().findVirtual(Container.class, name,
                        MethodType.methodType(void.class, CraftHumanEntity.class));
            } catch (ReflectiveOperationException e) {
                throw new ExceptionInInitializerError(e);
            }
        }

        static void open(Container container, CraftHumanEntity viewer) {
            call(OPEN, container, viewer);
        }

        static void close(Container container, CraftHumanEntity viewer) {
            call(CLOSE, container, viewer);
        }

        private static void call(MethodHandle method, Container container, CraftHumanEntity viewer) {
            try {
                method.invokeExact(container, viewer);
            } catch (RuntimeException | Error e) {
                throw e;
            } catch (Throwable e) {
                throw new IllegalStateException(e);
            }
        }
    }

    // Levels and chunks

    /** Returns the level behind a level or a part of one. */
    public static ServerLevel getMinecraftWorld(LevelAccessor level) {
        if (level instanceof ServerLevelAccessor server) {
            return server.getLevel();
        }
        throw new IllegalStateException("The level belongs to no world of this server");
    }

    /** Returns a chunk that is loaded. */
    public static @Nullable LevelChunk getChunkIfLoaded(ServerLevel level, int x, int z) {
        return level.getChunkSource().getChunkNow(x, z);
    }

    /** Returns the chunk of a block when it is loaded. */
    public static @Nullable LevelChunk getChunkIfLoaded(ServerLevel level, BlockPos pos) {
        return getChunkIfLoaded(level, pos.getX() >> CELL, pos.getZ() >> CELL);
    }

    /** Returns a chunk that is loaded. */
    public static @Nullable LevelChunk getChunkIfLoadedImmediately(ServerLevel level, int x, int z) {
        return getChunkIfLoaded(level, x, z);
    }

    /** Returns a block when its chunk is loaded. */
    public static @Nullable BlockState getBlockStateIfLoaded(ServerLevel level, BlockPos pos) {
        LevelChunk chunk = getChunkIfLoaded(level, pos);
        return chunk == null ? null : chunk.getBlockState(pos);
    }

    /** Returns the fluid of a block when its chunk is loaded. */
    public static @Nullable FluidState getFluidIfLoaded(ServerLevel level, BlockPos pos) {
        LevelChunk chunk = getChunkIfLoaded(level, pos);
        return chunk == null ? null : chunk.getFluidState(pos);
    }

    /** Returns the entities of a chunk that is loaded. */
    public static org.bukkit.entity.Entity[] getChunkEntities(ServerLevel level, int x, int z) {
        CraftWorld world = CraftWorld.of(level);
        return world.isChunkLoaded(x, z) ? world.getChunkAt(x, z).getEntities() : new org.bukkit.entity.Entity[0];
    }

    /** Tells whether a chunk is loaded. */
    public static boolean isChunkLoaded(ServerChunkCache chunks, int x, int z) {
        return chunks.hasChunk(x, z);
    }

    /** Returns a block of a chunk. */
    public static BlockState getBlockState(ChunkAccess chunk, int x, int y, int z) {
        return chunk.getBlockState(new BlockPos(x, y, z));
    }

    /** Returns the type of a block of a chunk. */
    public static Block getBlockIfLoaded(ChunkAccess chunk, BlockPos pos) {
        return chunk.getBlockState(pos).getBlock();
    }

    /** Returns a block of a chunk. */
    public static BlockState getBlockStateIfLoaded(ChunkAccess chunk, BlockPos pos) {
        return chunk.getBlockState(pos);
    }

    /** Returns the fluid of a block of a chunk. */
    public static FluidState getFluidIfLoaded(ChunkAccess chunk, BlockPos pos) {
        return chunk.getFluidState(pos);
    }

    /** Sets the biome of a cell of four blocks. */
    public static void setBiome(ChunkAccess chunk, int x, int y, int z, Holder<Biome> biome) {
        int block = Math.clamp((long) y << CELL_BITS, chunk.getMinY(), chunk.getMaxY());
        if (chunk.getSection(chunk.getSectionIndex(block)).getBiomes() instanceof PalettedContainer<Holder<Biome>> c) {
            c.set(x & CELL_MASK, block >> CELL_BITS & CELL_MASK, z & CELL_MASK, biome);
        } else {
            throw new IllegalStateException("The biomes of this chunk cannot change");
        }
    }

    /** Sets a rule for every world. */
    public static <T> void set(GameRules rules, GameRule<T> rule, T value, @Nullable ServerLevel level) {
        rules.set(rule, value, MinecraftServer.getServer());
    }

    // Blocks

    /** Tells whether a state belongs to a block. */
    public static boolean is(BlockState state, Block block) {
        return state.getBlock() == block;
    }

    /** Returns the experience a block drops for a tool. */
    public static int getExpDrop(Block block, BlockState state, ServerLevel level, BlockPos pos, ItemStack tool,
            boolean drops) {
        if (!drops) {
            return 0;
        }
        RandomSource random = level.getRandom();
        if (block instanceof SpawnerBlock) {
            return SPAWNER + random.nextInt(SPAWNER) + random.nextInt(SPAWNER);
        }
        int base = switch (block) {
            case DropExperienceBlock ore ->
                    ((IntProvider) WorldLevel.get(DropExperienceBlock.class, "xpRange", ore)).sample(random);
            case SculkSensorBlock sculk -> SCULK;
            case SculkShriekerBlock sculk -> SCULK;
            case SculkCatalystBlock sculk -> SCULK;
            default -> 0;
        };
        return base > 0 ? EnchantmentHelper.processBlockExperience(level, tool, base) : 0;
    }

    // Items

    /** Changes the type of a stack and keeps what was changed on it. */
    public static void setItem(ItemStack stack, Item item) {
        DataComponentPatch changed = stack.getComponentsPatch();
        WorldLevel.set(ItemStack.class, "item", stack, new ItemStack(item).typeHolder());
        WorldLevel.set(ItemStack.class, "components", stack, new PatchedDataComponentMap(item.components()));
        stack.applyComponents(changed);
    }

    // Recipes

    /** Adds a recipe to the server. */
    public static void addRecipe(RecipeManager manager, RecipeHolder<?> recipe) {
        PluginRecipes.add(recipe);
    }

    /** Makes an ingredient that takes only stacks equal to these. */
    public static Ingredient ofStacks(List<ItemStack> stacks) {
        return PluginRecipes.exact(stacks);
    }

    // Entities

    /** Returns every value of an entity. */
    public static List<SynchedEntityData.DataValue<?>> packAll(SynchedEntityData data) {
        List<SynchedEntityData.DataValue<?>> out = new ArrayList<>();
        for (SynchedEntityData.DataItem<?> item : items(data)) {
            out.add(item.value());
        }
        return out;
    }

    private static SynchedEntityData.DataItem<?>[] items(SynchedEntityData data) {
        return (SynchedEntityData.DataItem<?>[]) WorldLevel.get(SynchedEntityData.class, "itemsById", data);
    }

    /** Sends a value of an entity to everyone who sees it again. */
    public static void markDirty(SynchedEntityData data, EntityDataAccessor<?> accessor) {
        SynchedEntityData.DataItem<?> item = items(data)[accessor.id()];
        CraftEntity bukkit = switch (WorldLevel.get(SynchedEntityData.class, "entity", data)) {
            case LivePlayer player -> player.getBukkitEntity();
            case Entity entity -> BukkitMembers.linked(entity);
            default -> null;
        };
        if (bukkit == null) {
            item.setDirty(true);
            WorldLevel.set(SynchedEntityData.class, "isDirty", data, true);
            return;
        }
        var packet = new ClientboundSetEntityDataPacket(bukkit.getEntityId(), List.of(item.value()));
        ServerThread.execute(() -> {
            bukkit.getTrackedBy().forEach(player -> ((CraftPlayer) player).getHandle().connection.send(packet));
            if (bukkit instanceof CraftPlayer self) {
                self.getHandle().connection.send(packet);
            }
        });
    }

    /** Lets an entity use what it holds. */
    public static void startUsingItem(LivingEntity entity, InteractionHand hand, boolean again) {
        if (again) {
            entity.stopUsingItem();
        }
        entity.startUsingItem(hand);
    }

    /** Lets a cat sit down or stand up. */
    public static void setInSittingPose(Cat cat, boolean sits, boolean tell) {
        cat.setInSittingPose(sits);
    }

    /** Lets a wolf sit down or stand up. */
    public static void setInSittingPose(Wolf wolf, boolean sits, boolean tell) {
        wolf.setInSittingPose(sits);
    }

    /** Lets a parrot sit down or stand up. */
    public static void setInSittingPose(Parrot parrot, boolean sits, boolean tell) {
        parrot.setInSittingPose(sits);
    }

    /** Lets a fox sit down or stand up. */
    public static void setSitting(Fox fox, boolean sits, boolean tell) {
        fox.setSitting(sits);
    }

    /** Copies a damage source. */
    public static DamageSource copy(DamageSource from) {
        DamageSource made = Players.allocate(DamageSource.class);
        for (String field : new String[] {"type", "causingEntity", "directEntity", "damageSourcePosition"}) {
            WorldLevel.set(DamageSource.class, field, made, WorldLevel.get(DamageSource.class, field, from));
        }
        return made;
    }

    // Packets

    /** Returns the number of a team packet that adds or removes players. */
    public static int method(ClientboundSetPlayerTeamPacket.Action action) {
        return action == ClientboundSetPlayerTeamPacket.Action.ADD ? JOIN : LEAVE;
    }

    /** Returns the codec of a payload the server does not know. */
    public static <T extends FriendlyByteBuf> StreamCodec<T, DiscardedPayload> codec(Identifier id, int most) {
        return CustomPacketPayload.codec((payload, out) -> {
            if (Fields.DATA.get(payload) instanceof byte[] data) {
                out.writeBytes(data);
            }
        }, in -> {
            int size = in.readableBytes();
            if (size > most) {
                throw new IllegalArgumentException("The payload is over " + most + " bytes long");
            }
            byte[] data = new byte[size];
            in.readBytes(data);
            DiscardedPayload payload = new DiscardedPayload(id);
            Fields.DATA.set(payload, data);
            return payload;
        });
    }
}
