package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.entity.MagnetitePlayer;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import net.minecraft.network.Connection;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.server.network.ServerGamePacketListenerImpl;
import net.minecraft.util.RandomSource;
import net.minecraft.world.Container;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.ChestMenu;
import net.minecraft.world.inventory.InventoryMenu;
import net.minecraft.world.inventory.MenuType;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.bukkit.inventory.InventoryView;

/** Makes the server players and menus plugins read. */
public final class Players {

    private static final Method ALLOCATE;
    private static final Object UNSAFE;
    private static final Field INVENTORY_MENU;
    private static final Field CONTAINER_ID;
    private static final Field GAME_PROFILE;
    private static final Field ENTITY_DATA;
    private static final Field REMOVAL;
    private static final Field RANDOM;
    private static final Field DIMENSIONS;

    static {
        try {
            Class<?> unsafe = Class.forName("sun.misc.Unsafe");
            Field the = unsafe.getDeclaredField("theUnsafe");
            the.setAccessible(true);
            UNSAFE = the.get(null);
            ALLOCATE = unsafe.getMethod("allocateInstance", Class.class);
            INVENTORY_MENU = Player.class.getDeclaredField("inventoryMenu");
            INVENTORY_MENU.setAccessible(true);
            CONTAINER_ID = AbstractContainerMenu.class.getDeclaredField("containerId");
            CONTAINER_ID.setAccessible(true);
            GAME_PROFILE = Player.class.getDeclaredField("gameProfile");
            GAME_PROFILE.setAccessible(true);
            ENTITY_DATA = Entity.class.getDeclaredField("entityData");
            ENTITY_DATA.setAccessible(true);
            REMOVAL = Entity.class.getDeclaredField("removalReason");
            REMOVAL.setAccessible(true);
            RANDOM = Entity.class.getDeclaredField("random");
            RANDOM.setAccessible(true);
            DIMENSIONS = Entity.class.getDeclaredField("dimensions");
            DIMENSIONS.setAccessible(true);
        } catch (ReflectiveOperationException e) {
            throw new ExceptionInInitializerError(e);
        }
    }

    private Players() {
    }

    static <T> T allocate(Class<T> type) {
        try {
            return type.cast(ALLOCATE.invoke(UNSAFE, type));
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException("Cannot make a " + type.getName(), e);
        }
    }

    /** Makes the server player of a Bukkit player. */
    public static ServerPlayer create(CraftPlayer bukkit) {
        LivePlayer player = allocate(LivePlayer.class);
        try {
            OwnMenu own = allocate(OwnMenu.class);
            own.player = (MagnetitePlayer) bukkit;
            INVENTORY_MENU.set(player, own);
        } catch (IllegalAccessException e) {
            throw new IllegalStateException(e);
        }
        player.containerMenu = player.inventoryMenu;
        Connection connection = new Connection(null);
        ServerGamePacketListenerImpl game = new ServerGamePacketListenerImpl(connection, player);
        connection.setListener(game);
        player.attach(bukkit);
        player.server = MinecraftServer.getServer();
        player.connection = game;
        player.gameMode = LiveGameMode.of(player);
        try {
            ENTITY_DATA.set(player, player.getEntityData());
            RANDOM.set(player, RandomSource.create());
            showSize(player);
        } catch (IllegalAccessException e) {
            throw new IllegalStateException(e);
        }
        showProfile(player);
        return player;
    }

    /** Brings the fields plugins read level with Rust. */
    public static void catchUp(ServerPlayer player) {
        ((LivePlayer) player).catchUp();
    }

    /** Puts the current profile into the field plugins read. */
    public static void showProfile(ServerPlayer player) {
        try {
            GAME_PROFILE.set(player, player.getGameProfile());
        } catch (IllegalAccessException e) {
            throw new IllegalStateException(e);
        }
    }

    /** Puts the size of the current pose into the field Minecraft reads. */
    static void showSize(LivePlayer player) {
        try {
            DIMENSIONS.set(player, player.getDimensions(player.getPose()));
        } catch (IllegalAccessException e) {
            throw new IllegalStateException(e);
        }
    }

    /** Makes a server player that left count as removed. */
    public static void remove(ServerPlayer player) {
        try {
            REMOVAL.set(player, Entity.RemovalReason.UNLOADED_WITH_PLAYER);
        } catch (IllegalAccessException e) {
            throw new IllegalStateException(e);
        }
    }

    /** Gives a server player its game listener on the connection of its channel. */
    static void connect(ServerPlayer player, Connection connection) {
        ServerGamePacketListenerImpl game = new ServerGamePacketListenerImpl(connection, player);
        connection.setListener(game);
        player.connection = game;
    }

    /** A menu Rust runs. */
    interface Shown {

        /** Returns the Bukkit view. */
        InventoryView view();
    }

    private static final class OwnMenu extends InventoryMenu implements Shown {

        private MagnetitePlayer player;

        // Never runs.
        private OwnMenu(Inventory inventory, Player player) {
            super(inventory, true, player);
            throw new IllegalStateException();
        }

        @Override
        public InventoryView view() {
            return player.inventoryView();
        }
    }

    private static final class RustMenu extends ChestMenu implements Shown {

        private CraftPlayer player;

        // Never runs.
        private RustMenu(Inventory inventory, Container items) {
            super(MenuType.GENERIC_9x1, 0, inventory, items, 1);
            throw new IllegalStateException();
        }

        @Override
        public InventoryView view() {
            return player.getOpenInventory();
        }
    }

    /** Records the menu the client shows. */
    static void showMenu(ServerPlayer player, int containerId) {
        if (player.containerMenu.containerId == containerId) {
            return;
        }
        if (containerId == 0) {
            player.containerMenu = player.inventoryMenu;
            return;
        }
        RustMenu menu = allocate(RustMenu.class);
        menu.player = player.getBukkitEntity();
        try {
            CONTAINER_ID.setInt(menu, containerId);
        } catch (IllegalAccessException e) {
            throw new IllegalStateException(e);
        }
        player.containerMenu = menu;
    }
}
