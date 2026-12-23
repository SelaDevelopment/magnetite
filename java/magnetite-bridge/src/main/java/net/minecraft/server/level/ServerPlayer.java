// Magnetite's own server player under the Minecraft name. Not Mojang code.
package net.minecraft.server.level;

import com.google.common.cache.LoadingCache;
import com.mojang.authlib.GameProfile;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.entity.PlayerHost;
import dev.magnetite.bridge.vanilla.PlayerActs;
import dev.magnetite.bridge.vanilla.SenderSource;
import dev.magnetite.bridge.vanilla.SilentMenus;
import java.net.InetSocketAddress;
import java.util.Collection;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import net.minecraft.commands.CommandSource;
import net.minecraft.commands.CommandSourceStack;
import net.minecraft.core.Holder;
import net.minecraft.core.component.TypedDataComponent;
import net.minecraft.network.chat.ChatType;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.OutgoingChatMessage;
import net.minecraft.network.chat.RemoteChatSession;
import net.minecraft.network.protocol.game.CommonPlayerSpawnInfo;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.network.ServerGamePacketListenerImpl;
import net.minecraft.stats.ServerStatsCounter;
import net.minecraft.util.Util;
import net.minecraft.world.effect.MobEffect;
import net.minecraft.world.effect.MobEffectInstance;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.player.ChatVisiblity;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.ContainerSynchronizer;
import net.minecraft.world.inventory.RemoteSlot;
import net.minecraft.world.item.component.ResolvableProfile;
import net.minecraft.world.item.crafting.Recipe;
import net.minecraft.world.item.crafting.RecipeHolder;
import net.minecraft.world.level.GameType;
import net.minecraft.world.level.storage.LevelData;
import net.minecraft.world.level.storage.ValueInput;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.bukkit.craftbukkit.potion.CraftPotionEffectType;
import org.bukkit.craftbukkit.util.CraftNamespacedKey;
import org.bukkit.event.player.PlayerTeleportEvent;
import org.jspecify.annotations.Nullable;

/** A server player. Plugins make their own to show players that exist only in packets. */
public class ServerPlayer extends Player {

    /** The game packet listener. Set before plugins see an online player. */
    public ServerGamePacketListenerImpl connection;
    /** Where a player respawns. */
    public record RespawnConfig(LevelData.RespawnData respawnData, boolean forced) {

        /** Tells whether another respawn point is the same block. */
        public boolean isSamePosition(@Nullable RespawnConfig other) {
            return other != null && respawnData.globalPos().equals(other.respawnData.globalPos());
        }
    }

    /** The server. */
    public MinecraftServer server;
    /** The game mode state. */
    public ServerPlayerGameMode gameMode;
    /** The name in the player list of a player a plugin made. */
    public @Nullable Component listName;
    private ClientInformation information;
    private int windows;
    private ContainerSynchronizer containerSynchronizer;

    /** Creates a player that exists only for the packets a plugin sends. */
    @SuppressWarnings("this-escape")
    public ServerPlayer(MinecraftServer server, ServerLevel level, GameProfile profile, ClientInformation information) {
        super(level, profile);
        this.server = server;
        this.gameMode = new ServerPlayerGameMode(this);
        updateOptions(information);
        keepMenuHashes();
    }

    /** Gives the player the item hashes that plugins read. */
    protected final void keepMenuHashes() {
        this.containerSynchronizer = new SilentMenus() {

            // Plugins look this field up by its name.
            private final LoadingCache<TypedDataComponent<?>, Integer> cache =
                    hashes(ServerPlayer.this::registryAccess);

            @Override
            public RemoteSlot createSlot() {
                return new RemoteSlot.Synchronized(cache::getUnchecked);
            }
        };
    }

    /** Returns what menus without a window tell their changes to. */
    public final ContainerSynchronizer menuHashes() {
        return containerSynchronizer;
    }

    /** Never runs. */
    protected ServerPlayer() {
        super(null, null);
        throw new IllegalStateException();
    }

    /** Returns the Bukkit player. */
    public CraftPlayer getBukkitEntity() {
        throw new IllegalStateException(getGameProfile().name() + " exists only in packets and has no Bukkit player");
    }

    /** Takes over the skin layers and the main hand of client settings. */
    public void updateOptions(ClientInformation settings) {
        this.information = settings;
        getEntityData().set(DATA_PLAYER_MODE_CUSTOMISATION, (byte) settings.modelCustomisation());
        getEntityData().set(DATA_PLAYER_MAIN_HAND, settings.mainHand());
    }

    // Plugins look this method up on the class of the player.
    @Override
    protected void readAdditionalSaveData(ValueInput input) {
        super.readAdditionalSaveData(input);
    }

    /** Returns the next window id. */
    public int nextContainerCounter() {
        windows = windows % 100 + 1;
        return windows;
    }

    /** Shows the slots of a menu whose screen the client already has. */
    public void initMenu(AbstractContainerMenu menu) {
        // A player that exists only in packets has no window.
    }

    @Override
    public void closeContainer() {
        doCloseContainer();
    }

    @Override
    public void doCloseContainer() {
        containerMenu = inventoryMenu;
    }

    /** Returns the client settings. */
    public ClientInformation clientInformation() {
        return information;
    }

    @Override
    public ServerLevel level() {
        return (ServerLevel) super.level();
    }

    @Override
    public GameType gameMode() {
        return gameMode.getGameModeForPlayer();
    }

    @Override
    public ResolvableProfile getProfile() {
        return ResolvableProfile.createResolved(getGameProfile());
    }

    @Override
    public Component getDisplayName() {
        return getName();
    }

    /** Returns the name in the player list when a plugin set one. */
    public @Nullable Component getTabListDisplayName() {
        return listName;
    }

    /** Returns the order in the player list. */
    public int getTabListOrder() {
        return 0;
    }

    /** Returns the chat session. Rust keeps chat keys. */
    public @Nullable RemoteChatSession getChatSession() {
        return null;
    }

    // Everything below needs a player that is online.

    /** Tells whether the player left. */
    public boolean hasDisconnected() {
        return !getBukkitEntity().isOnline();
    }

    /** Leaves the vehicle before the player goes. */
    public void disconnect() {
        getBukkitEntity().leaveVehicle();
    }

    /** Returns the address of the player as text. */
    public String getIpAddress() {
        InetSocketAddress address = getBukkitEntity().getAddress();
        return address == null || address.getAddress() == null ? "<unknown>" : address.getAddress().getHostAddress();
    }

    /** Returns the view distance the client asks for. */
    public int requestedViewDistance() {
        return clientInformation().viewDistance();
    }

    /** Returns which messages the client shows. */
    public ChatVisiblity getChatVisibility() {
        return clientInformation().chatVisibility();
    }

    /** Tells whether the client shows colors in the chat. */
    public boolean canChatInColor() {
        return clientInformation().chatColors();
    }

    /** Tells whether the server list may show the player. */
    public boolean allowsListing() {
        return clientInformation().allowsListing();
    }

    /** Tells whether the client wants filtered text. */
    public boolean isTextFilteringEnabled() {
        return clientInformation().textFilteringEnabled();
    }

    /** Counts the player as active again. */
    public void resetLastActionTime() {
        getBukkitEntity().resetIdleDuration();
    }

    /** Returns when the player last did something. */
    public long getLastActionTime() {
        return Util.getMillis() - getBukkitEntity().getIdleDuration().toMillis();
    }

    /** Sends the client its health, food and experience again. */
    public void resetSentInfo() {
        ((MagnetitePlayer) getBukkitEntity()).resend(PlayerHost.RESEND_HEALTH);
    }

    /** Sends the client again what it may do. */
    @Override
    public void onUpdateAbilities() {
        ((MagnetitePlayer) getBukkitEntity()).resend(PlayerHost.RESEND_ABILITIES);
    }

    /** Returns a copy of the effects by their type. */
    @Override
    public Map<Holder<MobEffect>, MobEffectInstance> getActiveEffectsMap() {
        return PlayerActs.effects(getBukkitEntity());
    }

    /** Returns a copy of the effects. */
    @Override
    public Collection<MobEffectInstance> getActiveEffects() {
        return getActiveEffectsMap().values();
    }

    /** Tells whether the player has an effect. */
    @Override
    public boolean hasEffect(Holder<MobEffect> effect) {
        return getEffect(effect) != null;
    }

    /** Returns one effect. */
    @Override
    public @Nullable MobEffectInstance getEffect(Holder<MobEffect> effect) {
        return getActiveEffectsMap().get(effect);
    }

    /** Gives the player an effect. */
    @Override
    public boolean addEffect(MobEffectInstance effect, @Nullable Entity source) {
        return getBukkitEntity().addPotionEffect(PlayerActs.effect(effect));
    }

    /** Takes an effect from the player. */
    @Override
    public boolean removeEffect(Holder<MobEffect> effect) {
        boolean had = hasEffect(effect);
        getBukkitEntity().removePotionEffect(CraftPotionEffectType.minecraftToBukkit(effect.value()));
        return had;
    }

    /** Takes every effect from the player. */
    @Override
    public boolean removeAllEffects() {
        return getBukkitEntity().clearActivePotionEffects();
    }

    /** Returns what a client learns about the world it appears in. */
    public CommonPlayerSpawnInfo createCommonSpawnInfo(ServerLevel level) {
        return new CommonPlayerSpawnInfo(level.dimensionTypeRegistration(), level.dimension(),
                gameMode.getGameModeForPlayer(), Optional.ofNullable(gameMode.getPreviousGameModeForPlayer()),
                level.isFlat(), getLastDeathLocation(), getPortalCooldown(), level.getSeaLevel());
    }

    /** Shows a message in the chat or above the hotbar. */
    public void sendSystemMessage(Component message, boolean overlay) {
        if (overlay) {
            sendOverlayMessage(message);
        } else {
            sendSystemMessage(message);
        }
    }

    /** Shows a chat message. */
    public void sendChatMessage(OutgoingChatMessage message, boolean filtered, ChatType.Bound type) {
        message.sendToPlayer(this, filtered, type);
    }

    /** Returns what gets the messages of commands. */
    public CommandSource commandSource() {
        return new SenderSource(getBukkitEntity());
    }

    /** Returns the command source of the player. */
    public CommandSourceStack createCommandSourceStack() {
        return SenderSource.stack(getBukkitEntity());
    }

    /** Sets the game mode. */
    public boolean setGameMode(GameType type) {
        return gameMode.changeGameModeForPlayer(type);
    }

    /** Sets the experience level. */
    public void setExperienceLevels(int level) {
        getBukkitEntity().setLevel(level);
    }

    /** Sets the points towards the next level. */
    public void setExperiencePoints(int points) {
        float needed = getBukkitEntity().getExpToLevel();
        getBukkitEntity().setExp(Math.clamp(points / needed, 0F, (needed - 1) / needed));
    }

    /** Returns the statistics. */
    public ServerStatsCounter getStats() {
        return PlayerActs.stats(this);
    }

    /** Locks recipes. */
    public int resetRecipes(Collection<RecipeHolder<?>> recipes) {
        return getBukkitEntity().undiscoverRecipes(PlayerActs.keys(recipes));
    }

    /** Unlocks recipes by their keys. */
    public void awardRecipesByKey(List<ResourceKey<Recipe<?>>> recipes) {
        getBukkitEntity().discoverRecipes(recipes.stream()
                .map(key -> CraftNamespacedKey.fromMinecraft(key.identifier())).toList());
    }

    /** Returns the entity the player looks through. */
    public Entity getCamera() {
        return PlayerActs.camera(this);
    }

    /** Lets the player look through an entity. */
    public void setCamera(@Nullable Entity entity) {
        PlayerActs.camera(this, entity == null ? this : entity);
    }

    /** Returns the respawn point the player set. */
    public @Nullable RespawnConfig getRespawnConfig() {
        return PlayerActs.respawn(this);
    }

    /** Sets the respawn point. */
    public void setRespawnPosition(@Nullable RespawnConfig respawn, boolean tell) {
        PlayerActs.respawn(this, respawn, tell);
    }

    /** Takes the respawn point of another player. */
    public void copyRespawnPosition(ServerPlayer other) {
        setRespawnPosition(other.getRespawnConfig(), false);
    }

    /** Moves the player. */
    public void teleportTo(double x, double y, double z, PlayerTeleportEvent.TeleportCause cause) {
        connection.teleport(x, y, z, getYRot(), getXRot(), cause);
    }
}
