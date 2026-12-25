package dev.magnetite.bridge.vanilla;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.google.common.cache.LoadingCache;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.inventory.ItemMetaHandler;
import dev.magnetite.bridge.server.ServerRecipes;
import dev.magnetite.bridge.world.MagnetiteWorld;
import io.netty.buffer.Unpooled;
import it.unimi.dsi.fastutil.shorts.ShortOpenHashSet;
import it.unimi.dsi.fastutil.shorts.ShortSet;
import java.lang.reflect.Constructor;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.UUID;
import net.minecraft.core.BlockPos;
import net.minecraft.core.SectionPos;
import net.minecraft.core.component.DataComponents;
import net.minecraft.core.component.TypedDataComponent;
import net.minecraft.core.registries.Registries;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.DiscardedPayload;
import net.minecraft.network.protocol.game.ClientboundSectionBlocksUpdatePacket;
import net.minecraft.network.protocol.game.ClientboundSetPlayerTeamPacket;
import net.minecraft.network.syncher.EntityDataAccessor;
import net.minecraft.network.syncher.SyncedDataHolder;
import net.minecraft.network.syncher.SynchedEntityData;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.server.players.NameAndId;
import net.minecraft.util.HashOps;
import net.minecraft.world.Container;
import net.minecraft.world.SimpleContainer;
import net.minecraft.world.damagesource.DamageSource;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.ContainerSynchronizer;
import net.minecraft.world.inventory.Slot;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.item.component.ResolvableProfile;
import net.minecraft.world.item.crafting.Recipe;
import net.minecraft.world.item.crafting.RecipeManager;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.storage.PlayerDataStorage;
import net.minecraft.world.scores.PlayerTeam;
import net.minecraft.world.scores.Scoreboard;
import org.bukkit.Material;
import org.bukkit.craftbukkit.entity.CraftHumanEntity;
import org.bukkit.craftbukkit.entity.CraftLivingEntity;
import org.bukkit.event.entity.EntityDamageEvent.DamageCause;
import org.bukkit.inventory.meta.SkullMeta;
import org.junit.jupiter.api.Tag;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

/** Calls the members Mojang's classes get when they load. */
@Tag("vanilla")
class PluginMembersVanillaTest {

    /** A container that writes down who looks at it. */
    public static final class Watched extends SimpleContainer {

        private final List<String> calls = new ArrayList<>();

        Watched() {
            super(2);
        }

        /** Notes a viewer that came. */
        public void onOpen(CraftHumanEntity viewer) {
            calls.add("open");
        }

        /** Notes a viewer that left. */
        public void onClose(CraftHumanEntity viewer) {
            calls.add("close");
        }
    }

    /** A menu over one container. */
    private static final class Menu extends AbstractContainerMenu {

        Menu(Container container) {
            super(null, 1);
            addSlot(new Slot(container, 0, 0, 0, null));
            addSlot(new Slot(container, 1, 0, 0, null));
        }

        @Override
        public ItemStack quickMoveStack(Player player, int slot) {
            return ItemStack.EMPTY;
        }

        @Override
        public boolean stillValid(Player player) {
            return true;
        }
    }

    private static Object call(Object target, Class<?> owner, String name, Object... args)
            throws ReflectiveOperationException {
        for (Method method : owner.getMethods()) {
            if (method.getName().equals(name) && method.getParameterCount() == args.length) {
                return method.invoke(target, args);
            }
        }
        throw new NoSuchMethodException(name);
    }

    @Test
    void entitiesReturnTheirNarrowBukkitClass() throws NoSuchMethodException {
        assertEquals(CraftLivingEntity.class, LivingEntity.class.getMethod("getBukkitEntity").getReturnType());
        assertEquals(CraftHumanEntity.class, Player.class.getMethod("getBukkitEntity").getReturnType());
    }

    @Test
    void aContainerListsItsStacks() throws ReflectiveOperationException {
        SimpleContainer container = new SimpleContainer(3);
        container.setItem(1, new ItemStack(Items.STONE, 5));
        List<?> stacks = (List<?>) call(container, Container.class, "getContents");
        assertEquals(3, stacks.size());
        assertSame(container.getItem(1), stacks.get(1));
    }

    @Test
    void containersHearAboutAViewerOnce() throws ReflectiveOperationException {
        Watched left = new Watched();
        Watched entered = new Watched();
        call(new Menu(left), AbstractContainerMenu.class, "transferTo", new Menu(entered), null);
        assertEquals(List.of("close"), left.calls);
        assertEquals(List.of("open"), entered.calls);
        call(new Menu(entered), AbstractContainerMenu.class, "transferTo", new Menu(new SimpleContainer(2)), null);
        assertEquals(List.of("open", "close"), entered.calls);
    }

    @Test
    void aStackKeepsItsChangesWhenItsTypeChanges() throws ReflectiveOperationException {
        ItemStack stack = new ItemStack(Items.DIAMOND_SWORD);
        stack.setDamageValue(4);
        ItemStack.class.getMethod("setItem", Item.class).invoke(stack, Items.WOODEN_SWORD);
        assertSame(Items.WOODEN_SWORD, stack.getItem());
        assertEquals(4, stack.getDamageValue());
        assertEquals(new ItemStack(Items.WOODEN_SWORD).getMaxDamage(), stack.getMaxDamage());
    }

    @Test
    void aStateKnowsItsBlock() throws ReflectiveOperationException {
        Method is = BlockState.class.getMethod("is", Block.class);
        assertEquals(true, is.invoke(Blocks.STONE.defaultBlockState(), Blocks.STONE));
        assertEquals(false, is.invoke(Blocks.STONE.defaultBlockState(), Blocks.DIRT));
    }

    @Test
    void unknownPayloadsKeepTheirBytes() throws ReflectiveOperationException {
        Identifier id = Identifier.fromNamespaceAndPath("test", "channel");
        byte[] bytes = {1, 2, 3};
        DiscardedPayload payload = DiscardedPayload.class.getConstructor(Identifier.class, byte[].class)
                .newInstance(id, bytes);
        StreamCodec<FriendlyByteBuf, DiscardedPayload> codec = DiscardedPayload.codec(id, 100);
        FriendlyByteBuf wire = new FriendlyByteBuf(Unpooled.buffer());
        codec.encode(wire, payload);
        assertEquals(bytes.length, wire.readableBytes());
        DiscardedPayload read = codec.decode(wire);
        assertArrayEquals(bytes, (byte[]) DiscardedPayload.class.getMethod("data").invoke(read));
        assertFalse(wire.isReadable());
    }

    @Test
    void aSectionPacketCarriesTheBlocksOfAPlugin() throws ReflectiveOperationException {
        SectionPos section = SectionPos.of(1, 2, 3);
        BlockPos at = new BlockPos(17, 34, 51);
        ShortSet cells = new ShortOpenHashSet(new short[] {SectionPos.sectionRelativePos(at)});
        BlockState[] states = {Blocks.DIRT.defaultBlockState()};
        ClientboundSectionBlocksUpdatePacket packet = ClientboundSectionBlocksUpdatePacket.class
                .getConstructor(SectionPos.class, ShortSet.class, BlockState[].class)
                .newInstance(section, cells, states);
        List<String> seen = new ArrayList<>();
        packet.runUpdates((pos, state) -> seen.add(pos.toShortString() + " " + state.getBlock()));
        assertEquals(List.of(at.toShortString() + " " + Blocks.DIRT), seen);
    }

    @Test
    void aTeamPacketAddsManyPlayers() throws ReflectiveOperationException {
        PlayerTeam team = new PlayerTeam(new Scoreboard(), "red");
        ClientboundSetPlayerTeamPacket packet = (ClientboundSetPlayerTeamPacket) call(null,
                ClientboundSetPlayerTeamPacket.class, "createMultiplePlayerPacket", team, List.of("a", "b"),
                ClientboundSetPlayerTeamPacket.Action.ADD);
        assertEquals(ClientboundSetPlayerTeamPacket.Action.ADD, packet.getPlayerAction());
        assertEquals(List.of("a", "b"), List.copyOf(packet.getPlayers()));
        assertEquals("red", packet.getName());
    }

    @Test
    void entityDataPacksAllAndSendsAMarkedValueAgain() throws ReflectiveOperationException {
        SyncedDataHolder holder = new SyncedDataHolder() {
            @Override
            public void onSyncedDataUpdated(EntityDataAccessor<?> accessor) {
                // Nothing listens.
            }

            @Override
            public void onSyncedDataUpdated(List<SynchedEntityData.DataValue<?>> values) {
                // Nothing listens.
            }
        };
        SynchedEntityData data = entityData(holder);
        assertEquals(1, ((List<?>) call(data, SynchedEntityData.class, "packAll")).size());
        assertFalse(data.isDirty());
        call(data, SynchedEntityData.class, "markDirty", flags());
        assertTrue(data.isDirty());
        assertEquals(1, data.packDirty().size());
    }

    @SuppressWarnings("unchecked")
    private static EntityDataAccessor<Byte> flags() throws ReflectiveOperationException {
        Field field = Entity.class.getDeclaredField("DATA_SHARED_FLAGS_ID");
        field.setAccessible(true);
        return (EntityDataAccessor<Byte>) field.get(null);
    }

    private static SynchedEntityData entityData(SyncedDataHolder holder) throws ReflectiveOperationException {
        Constructor<?> made = SynchedEntityData.class.getDeclaredConstructors()[0];
        made.setAccessible(true);
        Constructor<?> item = SynchedEntityData.DataItem.class.getDeclaredConstructors()[0];
        item.setAccessible(true);
        SynchedEntityData.DataItem<?>[] items = {(SynchedEntityData.DataItem<?>) item.newInstance(flags(), (byte) 0)};
        return (SynchedEntityData) made.newInstance(holder, items);
    }

    @Test
    void aDamageSourceKeepsAKnownCause() throws ReflectiveOperationException {
        DamageSource source = Players.allocate(DamageSource.class);
        Method with = DamageSource.class.getMethod("knownCause", DamageCause.class);
        DamageSource known = (DamageSource) with.invoke(source, DamageCause.LAVA);
        assertEquals(DamageCause.LAVA, DamageSource.class.getMethod("knownCause").invoke(known));
        assertEquals(null, DamageSource.class.getMethod("knownCause").invoke(source));
    }

    @Test
    void theDataOfTheServerLoadsWhenAsked() {
        ServerData data = new ServerData();
        assertTrue(data.loaded().getRecipeManager().getRecipes().size() > 1000);
        assertNotNull(data.loaded().getAdvancements().get(Identifier.withDefaultNamespace("story/root")));
    }

    @Test
    void changedRecipesReplaceTheOnesOfTheGame() {
        ServerData data = new ServerData();
        RecipeManager game = data.loaded().getRecipeManager();
        String clay = "{\"type\":\"minecraft:stonecutting\",\"ingredient\":\"#minecraft:planks\","
                + "\"result\":{\"id\":\"minecraft:clay\",\"count\":3}}";
        ServerRecipes.Changes changes = new ServerRecipes.Changes(1, false, List.of(
                new ServerRecipes.Change("minecraft:stick", null), new ServerRecipes.Change("some:clay", clay),
                new ServerRecipes.Change("some:broken", "{\"type\":\"some:unknown\"}")));
        RecipeManager now = RecipeChanges.over(game, data.layers().compositeAccess(), changes);
        assertEquals(game.getRecipes().size(), now.getRecipes().size(), "one left and one came");
        assertTrue(game.byKey(recipe("minecraft:stick")).isPresent());
        assertFalse(now.byKey(recipe("minecraft:stick")).isPresent());
        assertTrue(now.byKey(recipe("some:clay")).isPresent());
        assertEquals(game.stonecutterRecipes().size() + 1, now.stonecutterRecipes().size());
        ServerRecipes.Changes cleared = new ServerRecipes.Changes(2, true,
                List.of(new ServerRecipes.Change("some:clay", clay)));
        assertEquals(1, RecipeChanges.over(game, data.layers().compositeAccess(), cleared).getRecipes().size());
    }

    private static ResourceKey<Recipe<?>> recipe(String id) {
        return ResourceKey.create(Registries.RECIPE, Identifier.parse(id));
    }

    @Test
    void menusOfAPlayerHashItemComponents() throws ReflectiveOperationException {
        LoadingCache<TypedDataComponent<?>, Integer> hashes = SilentMenus.hashes(() -> VanillaRuntime.protocols().access);
        TypedDataComponent<Integer> three = new TypedDataComponent<>(DataComponents.MAX_DAMAGE, 3);
        assertEquals(HashOps.CRC32C_INSTANCE.createInt(3).asInt(), hashes.getUnchecked(three));
        assertEquals(1, hashes.size());
        assertEquals(LoadingCache.class, Class.forName(ServerPlayer.class.getName() + "$1").getDeclaredField("cache")
                .getType());
        assertEquals(ContainerSynchronizer.class,
                ServerPlayer.class.getDeclaredField("containerSynchronizer").getType());
    }

    @Test
    void headsTakeProfilesInTheirField() throws ReflectiveOperationException {
        SkullMeta meta = (SkullMeta) ItemMetaHandler.create(Material.PLAYER_HEAD);
        Field profile = meta.getClass().getDeclaredField("profile");
        profile.setAccessible(true);
        profile.set(meta, ResolvableProfile.createUnresolved("New"));
        assertEquals("New", meta.getPlayerProfile().getName());
    }

    @Test
    void worldsAndPlayersNameTheirHandlesThemselves() throws ReflectiveOperationException {
        assertEquals(ServerLevel.class, MagnetiteWorld.class.getDeclaredMethod("getHandle").getReturnType());
        assertEquals(ServerPlayer.class, MagnetitePlayer.class.getDeclaredMethod("getHandle").getReturnType());
    }

    @Test
    void playerFilesTellTheirFolder(@TempDir Path world) throws ReflectiveOperationException {
        for (boolean saved : new boolean[] {true, false}) {
            PlayerDataStorage files = LivePlayerList.files(world, saved);
            assertEquals(world.resolve("players/data").toFile(),
                    PlayerDataStorage.class.getMethod("getPlayerDir").invoke(files));
            assertTrue(files.load(new NameAndId(UUID.randomUUID(), "nobody")).isEmpty());
        }
    }

    @Test
    void playerFilesStayUnwrittenWhenTheyAreNotSaved(@TempDir Path world) throws ReflectiveOperationException {
        Path folder = world.resolve("players/data");
        assertTrue(folder.toFile().mkdirs());
        ServerPlayer player = Players.allocate(ServerPlayer.class);
        LivePlayerList.files(world, false).save(player);
        assertEquals(0, folder.toFile().list().length);
    }
}
