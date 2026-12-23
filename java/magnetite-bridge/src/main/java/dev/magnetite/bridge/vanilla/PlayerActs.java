package dev.magnetite.bridge.vanilla;

import com.destroystokyo.paper.ClientOption;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import io.papermc.paper.entity.TeleportFlag;
import java.util.ArrayList;
import java.util.Collection;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.OptionalInt;
import java.util.Set;
import net.minecraft.core.Holder;
import net.minecraft.network.chat.Component;
import net.minecraft.network.protocol.game.ClientboundSetCameraPacket;
import net.minecraft.server.level.ClientInformation;
import net.minecraft.server.level.ParticleStatus;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.stats.ServerStatsCounter;
import net.minecraft.world.MenuProvider;
import net.minecraft.world.effect.MobEffect;
import net.minecraft.world.effect.MobEffectInstance;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.PositionMoveRotation;
import net.minecraft.world.entity.Relative;
import net.minecraft.world.entity.player.ChatVisiblity;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.item.crafting.RecipeHolder;
import net.minecraft.world.level.storage.LevelData;
import net.minecraft.world.phys.Vec3;
import org.bukkit.GameMode;
import org.bukkit.Location;
import org.bukkit.NamespacedKey;
import org.bukkit.craftbukkit.CraftWorld;
import org.bukkit.craftbukkit.entity.CraftEntity;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.bukkit.craftbukkit.potion.CraftPotionEffectType;
import org.bukkit.craftbukkit.util.CraftLocation;
import org.bukkit.craftbukkit.util.CraftNamespacedKey;
import org.bukkit.craftbukkit.util.CraftVector;
import org.bukkit.event.player.PlayerTeleportEvent;
import org.bukkit.potion.PotionEffect;
import org.jspecify.annotations.Nullable;

/** What server players do through their Bukkit player. */
public final class PlayerActs {

    // The relative parts of a teleport and the flags Bukkit has for them.
    private static final Map<Relative, TeleportFlag> KEPT = Map.of(
            Relative.DELTA_X, TeleportFlag.Relative.VELOCITY_X,
            Relative.DELTA_Y, TeleportFlag.Relative.VELOCITY_Y,
            Relative.DELTA_Z, TeleportFlag.Relative.VELOCITY_Z,
            Relative.ROTATE_DELTA, TeleportFlag.Relative.VELOCITY_ROTATION);

    private PlayerActs() {
    }

    /** Returns the effects of a player by their Minecraft type. */
    public static Map<Holder<MobEffect>, MobEffectInstance> effects(CraftPlayer player) {
        Map<Holder<MobEffect>, MobEffectInstance> out = new LinkedHashMap<>();
        for (PotionEffect effect : player.getActivePotionEffects()) {
            Holder<MobEffect> type = CraftPotionEffectType.bukkitToMinecraftHolder(effect.getType());
            out.put(type, new MobEffectInstance(type, effect.getDuration(), effect.getAmplifier(), effect.isAmbient(),
                    effect.hasParticles(), effect.hasIcon()));
        }
        return out;
    }

    /** Returns the Bukkit form of an effect. */
    public static PotionEffect effect(MobEffectInstance effect) {
        return new PotionEffect(CraftPotionEffectType.minecraftToBukkit(effect.getEffect().value()), effect.getDuration(),
                effect.getAmplifier(), effect.isAmbient(), effect.isVisible(), effect.showIcon());
    }

    /** Returns the statistics of a player. */
    public static ServerStatsCounter stats(ServerPlayer player) {
        return LiveStats.of(player.getBukkitEntity());
    }

    /** Returns the keys of recipes. */
    public static List<NamespacedKey> keys(Collection<RecipeHolder<?>> recipes) {
        return recipes.stream().map(recipe -> CraftNamespacedKey.fromMinecraft(recipe.id().identifier())).toList();
    }

    /** Returns the client settings of a player. */
    static ClientInformation settings(LivePlayer player) {
        CraftPlayer bukkit = player.getBukkitEntity();
        return new ClientInformation(bukkit.getClientOption(ClientOption.LOCALE),
                bukkit.getClientOption(ClientOption.VIEW_DISTANCE),
                ChatVisiblity.values()[bukkit.getClientOption(ClientOption.CHAT_VISIBILITY).ordinal()],
                bukkit.getClientOption(ClientOption.CHAT_COLORS_ENABLED),
                bukkit.getClientOption(ClientOption.SKIN_PARTS).getRaw(), player.getMainArm(),
                bukkit.getClientOption(ClientOption.TEXT_FILTERING_ENABLED),
                bukkit.getClientOption(ClientOption.ALLOW_SERVER_LISTINGS),
                ParticleStatus.values()[bukkit.getClientOption(ClientOption.PARTICLE_VISIBILITY).ordinal()]);
    }

    /** Opens a menu. */
    static OptionalInt open(LivePlayer player, @Nullable MenuProvider provider) {
        if (provider == null) {
            return OptionalInt.empty();
        }
        if (player.containerMenu != player.inventoryMenu) {
            player.closeContainer();
        }
        AbstractContainerMenu menu = provider.createMenu(player.nextContainerCounter(), player.getInventory(), player);
        if (menu == null) {
            return OptionalInt.empty();
        }
        if (MenuMembers.title(menu) == null) {
            MenuMembers.title(menu, provider.getDisplayName());
        }
        PluginMembers.transferTo(player.containerMenu, menu, player.getBukkitEntity());
        player.containerMenu = menu;
        player.initMenu(menu);
        return OptionalInt.of(menu.containerId);
    }

    /** Returns the entity a player looks through. */
    public static Entity camera(ServerPlayer player) {
        return player.getBukkitEntity().getSpectatorTarget() instanceof CraftEntity target ? target.getHandle()
                : player;
    }

    /** Lets a player look through an entity. */
    public static void camera(ServerPlayer player, Entity entity) {
        CraftPlayer bukkit = player.getBukkitEntity();
        if (bukkit.getGameMode() == GameMode.SPECTATOR) {
            bukkit.setSpectatorTarget(entity == player ? null : LiveEntity.bukkit(entity));
        } else {
            player.connection.send(new ClientboundSetCameraPacket(entity));
        }
    }

    /** Returns the respawn point a player set. */
    public static ServerPlayer.@Nullable RespawnConfig respawn(ServerPlayer player) {
        CraftPlayer bukkit = player.getBukkitEntity();
        Location at = bukkit.getRespawnLocation(false);
        if (at == null || !(at.getWorld() instanceof CraftWorld world)) {
            return null;
        }
        return new ServerPlayer.RespawnConfig(LevelData.RespawnData.of(world.getHandle().dimension(),
                CraftLocation.toBlockPos(at), at.getYaw(), at.getPitch()),
                ((MagnetitePlayer) bukkit).hasForcedRespawn());
    }

    /** Sets the respawn point of a player. */
    public static void respawn(ServerPlayer player, ServerPlayer.@Nullable RespawnConfig respawn, boolean tell) {
        CraftPlayer bukkit = player.getBukkitEntity();
        if (respawn == null) {
            bukkit.setRespawnLocation(null, true);
            return;
        }
        if (tell && !respawn.isSamePosition(respawn(player))) {
            player.sendSystemMessage(Component.translatable("block.minecraft.set_spawn"));
        }
        LevelData.RespawnData spawn = respawn.respawnData();
        bukkit.setRespawnLocation(CraftLocation.toBukkit(spawn.pos(), player.server.getLevel(spawn.dimension()),
                spawn.yaw(), spawn.pitch()), respawn.forced());
    }

    /** Moves a player to a place that may be relative. */
    public static boolean teleport(ServerPlayer player, ServerLevel level, PositionMoveRotation wanted,
            Set<Relative> relatives, PlayerTeleportEvent.TeleportCause cause) {
        CraftPlayer bukkit = player.getBukkitEntity();
        Vec3 speed = player.getDeltaMovement();
        PositionMoveRotation to = PositionMoveRotation.calculateAbsolute(new PositionMoveRotation(player.position(),
                speed, player.getYRot(), player.getXRot()), wanted, relatives);
        List<TeleportFlag> kept = new ArrayList<>();
        relatives.forEach(relative -> {
            if (KEPT.containsKey(relative)) {
                kept.add(KEPT.get(relative));
            }
        });
        boolean moved = bukkit.teleport(CraftLocation.toBukkit(to.position(), level, to.yRot(), to.xRot()), cause,
                kept.toArray(TeleportFlag[]::new));
        if (moved && !wanted.deltaMovement().equals(Vec3.ZERO)) {
            bukkit.setVelocity(CraftVector.toBukkit(to.deltaMovement()));
        }
        return moved;
    }
}
