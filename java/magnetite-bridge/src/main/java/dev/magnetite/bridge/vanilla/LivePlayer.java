package dev.magnetite.bridge.vanilla;

import static net.kyori.adventure.text.Component.text;

import com.mojang.authlib.GameProfile;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.entity.PlayerHost;
import io.papermc.paper.adventure.PaperAdventure;
import java.net.InetSocketAddress;
import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.OptionalInt;
import java.util.Set;
import java.util.UUID;
import net.minecraft.commands.CommandSource;
import net.minecraft.core.BlockPos;
import net.minecraft.core.GlobalPos;
import net.minecraft.core.Holder;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.component.DataComponents;
import net.minecraft.network.chat.Component;
import net.minecraft.network.protocol.common.ClientboundShowDialogPacket;
import net.minecraft.network.protocol.game.ClientboundMerchantOffersPacket;
import net.minecraft.network.protocol.game.ClientboundOpenBookPacket;
import net.minecraft.network.syncher.EntityDataAccessor;
import net.minecraft.network.syncher.SynchedEntityData;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.dialog.Dialog;
import net.minecraft.server.level.ClientInformation;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.server.permissions.LevelBasedPermissionSet;
import net.minecraft.server.permissions.PermissionSet;
import net.minecraft.stats.Stat;
import net.minecraft.util.Util;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.MenuProvider;
import net.minecraft.world.effect.MobEffect;
import net.minecraft.world.effect.MobEffectInstance;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.EntityTypes;
import net.minecraft.world.entity.HumanoidArm;
import net.minecraft.world.entity.PositionMoveRotation;
import net.minecraft.world.entity.Relative;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.entity.player.PlayerModelPart;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.component.ResolvableProfile;
import net.minecraft.world.item.crafting.Recipe;
import net.minecraft.world.item.crafting.RecipeHolder;
import net.minecraft.world.item.trading.MerchantOffers;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.GameType;
import net.minecraft.world.level.block.entity.SignBlockEntity;
import net.minecraft.world.level.block.entity.SignTextSlot;
import net.minecraft.world.level.portal.TeleportTransition;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.Vec3;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.block.Sign;
import org.bukkit.block.sign.Side;
import org.bukkit.craftbukkit.CraftWorld;
import org.bukkit.craftbukkit.entity.CraftEntity;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.bukkit.craftbukkit.potion.CraftPotionEffectType;
import org.bukkit.craftbukkit.util.CraftNamespacedKey;
import org.bukkit.event.inventory.InventoryCloseEvent;
import org.bukkit.event.player.PlayerTeleportEvent;
import org.bukkit.inventory.MainHand;
import org.bukkit.util.BoundingBox;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** The server player of a Bukkit player. */
public final class LivePlayer extends ServerPlayer {

    // Rust gives its menus the ids up to this one.
    private static final int RUST_WINDOWS = 100;
    private static final int OWN_WINDOWS = 26;

    private CraftPlayer bukkit;
    private @Nullable SyncedData synced;
    private volatile int syncedTick;
    private @Nullable LiveInventory inventory;
    private int windows;

    // Never runs.
    private LivePlayer() {
        throw new IllegalStateException();
    }

    /** Ties the player to its Bukkit player. Called once right after allocation. */
    void attach(CraftPlayer player) {
        this.bukkit = player;
        keepMenuHashes();
    }

    @Override
    public CraftPlayer getBukkitEntity() {
        return bukkit;
    }

    /** Brings the synched data level once per tick. */
    public void catchUp() {
        int tick = Bukkit.getCurrentTick();
        if (tick != syncedTick) {
            syncedTick = tick;
            getEntityData();
            Players.showSize(this);
        }
    }

    /** Returns the synched data as clients have it. */
    @Override
    public SynchedEntityData getEntityData() {
        synchronized (this) {
            SyncedData known = synced;
            if (known == null) {
                SynchedEntityData.Builder builder = new SynchedEntityData.Builder(this);
                SyncedData.defineShared(builder, getMaxAirSupply());
                defineSynchedData(builder);
                known = new SyncedData(builder.build());
                synced = known;
            }
            return known.refresh(getId());
        }
    }

    @Override
    public void onSyncedDataUpdated(EntityDataAccessor<?> accessor) {
        // Rust owns what a change means.
    }

    @Override
    public void onSyncedDataUpdated(List<SynchedEntityData.DataValue<?>> updatedItems) {
        // Rust owns what a change means.
    }

    @Override
    public synchronized Inventory getInventory() {
        LiveInventory known = inventory;
        if (known == null) {
            known = new LiveInventory(this);
            inventory = known;
        }
        return known;
    }

    /** Returns the next window id of a menu a plugin runs. */
    @Override
    public synchronized int nextContainerCounter() {
        windows = windows % OWN_WINDOWS + 1;
        return RUST_WINDOWS + windows;
    }

    @Override
    public void initMenu(AbstractContainerMenu menu) {
        if (menu != inventoryMenu) {
            MenuLink.show(menu);
        }
    }

    @Override
    public void closeContainer() {
        containerMenu = inventoryMenu;
        bukkit.closeInventory();
    }

    @Override
    public void doCloseContainer() {
        containerMenu = inventoryMenu;
        endMenu(InventoryCloseEvent.Reason.UNKNOWN);
    }

    /** Closes the open menu for plugins and leaves the client to the caller. */
    public void endMenu(InventoryCloseEvent.Reason reason) {
        ((MagnetitePlayer) bukkit).closeInventory(reason, false);
    }

    @Override
    public boolean hasInfiniteMaterials() {
        return isCreative();
    }

    @Override
    public ServerLevel level() {
        return ((CraftWorld) bukkit.getWorld()).getHandle();
    }

    @Override
    public UUID getUUID() {
        return bukkit.getUniqueId();
    }

    @Override
    public String getStringUUID() {
        return bukkit.getUniqueId().toString();
    }

    @Override
    public int getId() {
        return bukkit.getEntityId();
    }

    @Override
    public GameProfile getGameProfile() {
        return bukkit.getProfile();
    }

    @Override
    public ResolvableProfile getProfile() {
        return ResolvableProfile.createResolved(getGameProfile());
    }

    @Override
    public Component getName() {
        return Component.literal(bukkit.getName());
    }

    @Override
    public Component getDisplayName() {
        return PaperAdventure.asVanilla(bukkit.displayName());
    }

    @Override
    public String getScoreboardName() {
        return bukkit.getName();
    }

    @Override
    public @Nullable Component getTabListDisplayName() {
        var list = bukkit.playerListName();
        return list.equals(text(bukkit.getName())) ? null : PaperAdventure.asVanilla(list);
    }

    @Override
    public int getTabListOrder() {
        return bukkit.getPlayerListOrder();
    }

    @Override
    public boolean isModelPartShown(PlayerModelPart part) {
        return true;
    }

    @Override
    public GameType gameMode() {
        return GameType.byId(bukkit.getGameMode().getValue());
    }

    @Override
    public boolean isSpectator() {
        return gameMode() == GameType.SPECTATOR;
    }

    @Override
    public boolean isCreative() {
        return gameMode() == GameType.CREATIVE;
    }

    @Override
    public HumanoidArm getMainArm() {
        return bukkit.getMainHand() == MainHand.LEFT ? HumanoidArm.LEFT : HumanoidArm.RIGHT;
    }

    @Override
    public Optional<GlobalPos> getLastDeathLocation() {
        Location at = bukkit.getLastDeathLocation();
        return at == null || !(at.getWorld() instanceof CraftWorld world) ? Optional.empty()
                : Optional.of(new GlobalPos(world.getHandle().dimension(),
                        BlockPos.containing(at.getX(), at.getY(), at.getZ())));
    }

    @Override
    public int getPortalCooldown() {
        return bukkit.getPortalCooldown();
    }

    @Override
    public BlockPos blockPosition() {
        Location at = bukkit.getLocation();
        return BlockPos.containing(at.getX(), at.getY(), at.getZ());
    }

    @Override
    public Vec3 position() {
        Location at = bukkit.getLocation();
        return new Vec3(at.getX(), at.getY(), at.getZ());
    }

    @Override
    public ChunkPos chunkPosition() {
        return ChunkPos.containing(blockPosition());
    }

    @Override
    public double getEyeY() {
        return position().y + bukkit.getEyeHeight();
    }

    @Override
    @SuppressWarnings("deprecation")
    public boolean onGround() {
        return bukkit.isOnGround();
    }

    @Override
    public boolean isVehicle() {
        return !bukkit.isEmpty();
    }

    @Override
    public @Nullable Entity getVehicle() {
        return bukkit.getVehicle() instanceof CraftEntity vehicle ? vehicle.getHandle() : null;
    }

    @Override
    public Set<String> entityTags() {
        return bukkit.getScoreboardTags();
    }

    @Override
    public boolean addTag(String tag) {
        return bukkit.addScoreboardTag(tag);
    }

    @Override
    public boolean removeTag(String tag) {
        return bukkit.removeScoreboardTag(tag);
    }

    /** Answers getBoundingBox. */
    public AABB box() {
        BoundingBox box = bukkit.getBoundingBox();
        return new AABB(box.getMinX(), box.getMinY(), box.getMinZ(), box.getMaxX(), box.getMaxY(), box.getMaxZ());
    }

    /** Answers getPassengers. */
    public List<Entity> riders() {
        List<Entity> out = new ArrayList<>();
        for (var rider : bukkit.getPassengers()) {
            if (rider instanceof CraftEntity known) {
                out.add(known.getHandle());
            }
        }
        return out;
    }

    /** Answers getBbWidth. */
    public float width() {
        return (float) bukkit.getWidth();
    }

    /** Answers getBbHeight. */
    public float height() {
        return (float) bukkit.getHeight();
    }

    /** Answers getEyeHeight. */
    public float eyes() {
        return (float) bukkit.getEyeHeight();
    }

    @Override
    public float getXRot() {
        return bukkit.getLocation().getPitch();
    }

    @Override
    public float getYRot() {
        return bukkit.getLocation().getYaw();
    }

    @Override
    public float getYHeadRot() {
        return bukkit.getLocation().getYaw();
    }

    @Override
    public Vec3 getDeltaMovement() {
        Vector v = bukkit.getVelocity();
        return new Vec3(v.getX(), v.getY(), v.getZ());
    }

    @Override
    public EntityType<?> getType() {
        return EntityTypes.PLAYER;
    }

    @Override
    public RegistryAccess registryAccess() {
        return VanillaRuntime.registries();
    }

    // What the server player does for the client

    @Override
    public ClientInformation clientInformation() {
        return PlayerActs.settings(this);
    }

    @Override
    public boolean hasDisconnected() {
        return !bukkit.isOnline();
    }

    @Override
    public void disconnect() {
        bukkit.leaveVehicle();
    }

    @Override
    public String getIpAddress() {
        InetSocketAddress address = bukkit.getAddress();
        return address == null || address.getAddress() == null ? super.getIpAddress()
                : address.getAddress().getHostAddress();
    }

    @Override
    public void resetLastActionTime() {
        bukkit.resetIdleDuration();
    }

    @Override
    public long getLastActionTime() {
        return Util.getMillis() - bukkit.getIdleDuration().toMillis();
    }

    @Override
    public void resetSentInfo() {
        ((MagnetitePlayer) bukkit).resend(PlayerHost.RESEND_HEALTH);
    }

    @Override
    public void onUpdateAbilities() {
        ((MagnetitePlayer) bukkit).resend(PlayerHost.RESEND_ABILITIES);
    }

    @Override
    public CommandSource commandSource() {
        return new SenderSource(bukkit);
    }

    @Override
    public Entity getCamera() {
        return PlayerActs.camera(this);
    }

    @Override
    public void setCamera(@Nullable Entity entity) {
        PlayerActs.camera(this, entity == null ? this : entity);
    }

    @Override
    public @Nullable RespawnConfig getRespawnConfig() {
        return PlayerActs.respawn(this);
    }

    @Override
    public void setRespawnPosition(@Nullable RespawnConfig respawn, boolean tell) {
        PlayerActs.respawn(this, respawn, tell);
    }

    // Effects are copies

    @Override
    public Map<Holder<MobEffect>, MobEffectInstance> getActiveEffectsMap() {
        return PlayerActs.effects(bukkit);
    }

    @Override
    public Collection<MobEffectInstance> getActiveEffects() {
        return getActiveEffectsMap().values();
    }

    @Override
    public boolean hasEffect(Holder<MobEffect> effect) {
        return getEffect(effect) != null;
    }

    @Override
    public @Nullable MobEffectInstance getEffect(Holder<MobEffect> effect) {
        return getActiveEffectsMap().get(effect);
    }

    @Override
    public boolean addEffect(MobEffectInstance effect, @Nullable Entity source) {
        return bukkit.addPotionEffect(PlayerActs.effect(effect));
    }

    @Override
    public boolean removeEffect(Holder<MobEffect> effect) {
        boolean had = hasEffect(effect);
        bukkit.removePotionEffect(CraftPotionEffectType.minecraftToBukkit(effect.value()));
        return had;
    }

    @Override
    public boolean removeAllEffects() {
        return bukkit.clearActivePotionEffects();
    }

    @Override
    public PermissionSet permissions() {
        return bukkit.isOp() ? LevelBasedPermissionSet.OWNER : PermissionSet.NO_PERMISSIONS;
    }

    @Override
    public void sendSystemMessage(Component message) {
        bukkit.sendMessage(PaperAdventure.asAdventure(message));
    }

    @Override
    public void sendOverlayMessage(Component message) {
        bukkit.sendActionBar(PaperAdventure.asAdventure(message));
    }

    @Override
    public OptionalInt openMenu(@Nullable MenuProvider provider) {
        return PlayerActs.open(this, provider);
    }

    @Override
    public void openDialog(Holder<Dialog> dialog) {
        connection.send(new ClientboundShowDialogPacket(dialog));
    }

    @Override
    public void sendMerchantOffers(int containerId, MerchantOffers offers, int level, int experience,
            boolean progress, boolean restocks) {
        connection.send(new ClientboundMerchantOffersPacket(containerId, offers, level, experience, progress,
                restocks));
    }

    @Override
    public void openItemGui(ItemStack stack, InteractionHand hand) {
        if (stack.has(DataComponents.WRITTEN_BOOK_CONTENT)) {
            connection.send(new ClientboundOpenBookPacket(hand));
        }
    }

    @Override
    public void openTextEdit(SignBlockEntity sign, SignTextSlot slot) {
        BlockPos at = sign.getBlockPos();
        if (bukkit.getWorld().getBlockAt(at.getX(), at.getY(), at.getZ()).getState() instanceof Sign shown) {
            bukkit.openSign(shown, slot == SignTextSlot.FRONT ? Side.FRONT : Side.BACK);
        }
    }

    @Override
    public void awardStat(Stat<?> stat, int count) {
        getStats().increment(this, stat, count);
    }

    @Override
    public void resetStat(Stat<?> stat) {
        getStats().setValue(this, stat, 0);
    }

    @Override
    public int awardRecipes(Collection<RecipeHolder<?>> recipes) {
        return bukkit.discoverRecipes(PlayerActs.keys(recipes));
    }

    @Override
    public void awardRecipesByKey(List<ResourceKey<Recipe<?>>> recipes) {
        bukkit.discoverRecipes(recipes.stream()
                .map(key -> CraftNamespacedKey.fromMinecraft(key.identifier())).toList());
    }

    @Override
    public int resetRecipes(Collection<RecipeHolder<?>> recipes) {
        return bukkit.undiscoverRecipes(PlayerActs.keys(recipes));
    }

    @Override
    public void setExperienceLevels(int level) {
        bukkit.setLevel(level);
    }

    @Override
    public void setExperiencePoints(int points) {
        float needed = bukkit.getExpToLevel();
        bukkit.setExp(Math.clamp(points / needed, 0F, (needed - 1) / needed));
    }

    @Override
    public void giveExperiencePoints(int points) {
        bukkit.giveExp(points);
    }

    @Override
    public void giveExperienceLevels(int levels) {
        bukkit.giveExpLevels(levels);
    }

    // Moves

    @Override
    public void teleportTo(double x, double y, double z) {
        connection.teleport(x, y, z, getYRot(), getXRot());
    }

    @Override
    public void teleportTo(double x, double y, double z, PlayerTeleportEvent.TeleportCause cause) {
        connection.teleport(x, y, z, getYRot(), getXRot(), cause);
    }

    @Override
    public void teleportRelative(double x, double y, double z) {
        Vec3 at = position();
        teleportTo(at.x + x, at.y + y, at.z + z);
    }

    @Override
    public boolean teleportTo(ServerLevel level, double x, double y, double z, Set<Relative> relatives, float yaw,
            float pitch, boolean resetCamera) {
        if (resetCamera) {
            setCamera(this);
        }
        return PlayerActs.teleport(this, level, new PositionMoveRotation(new Vec3(x, y, z), Vec3.ZERO, yaw, pitch),
                relatives, PlayerTeleportEvent.TeleportCause.UNKNOWN);
    }

    @Override
    public @Nullable ServerPlayer teleport(TeleportTransition transition) {
        if (!PlayerActs.teleport(this, transition.newLevel(), PositionMoveRotation.of(transition),
                transition.relatives(), PlayerTeleportEvent.TeleportCause.UNKNOWN)) {
            return null;
        }
        transition.postTeleportTransition().onTransition(this);
        return this;
    }

    @Override
    public void dismountTo(double x, double y, double z) {
        bukkit.leaveVehicle();
        teleportTo(x, y, z);
    }
}
