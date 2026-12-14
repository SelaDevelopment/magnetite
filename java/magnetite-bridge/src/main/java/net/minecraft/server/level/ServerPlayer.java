// Magnetite's own server player under the Minecraft name, ahead of Mojang's jar. Not Mojang code.
package net.minecraft.server.level;

import static net.kyori.adventure.text.Component.text;

import com.mojang.authlib.GameProfile;
import dev.magnetite.bridge.vanilla.SyncedData;
import dev.magnetite.bridge.vanilla.VanillaRuntime;
import io.papermc.paper.adventure.PaperAdventure;
import java.util.List;
import java.util.UUID;
import net.minecraft.core.BlockPos;
import net.minecraft.core.RegistryAccess;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.RemoteChatSession;
import net.minecraft.network.syncher.EntityDataAccessor;
import net.minecraft.network.syncher.SynchedEntityData;
import net.minecraft.server.network.ServerGamePacketListenerImpl;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.EntityTypes;
import net.minecraft.world.entity.HumanoidArm;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.entity.player.PlayerModelPart;
import net.minecraft.world.item.component.ResolvableProfile;
import net.minecraft.world.level.GameType;
import net.minecraft.world.phys.Vec3;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.craftbukkit.CraftWorld;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.bukkit.inventory.MainHand;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** The server side player that CraftPlayer getHandle returns. */
public class ServerPlayer extends Player {

    /** The game packet listener, which holds the connection. Set before plugins see the player. */
    public ServerGamePacketListenerImpl connection;
    private CraftPlayer bukkit;
    private @Nullable SyncedData synced;
    private volatile int syncedTick;

    // Never runs, the bridge allocates players without a constructor.
    private ServerPlayer() {
        super(null, null);
        throw new IllegalStateException();
    }

    /** Ties the player to its Bukkit player. Called once right after allocation. */
    public void attach(CraftPlayer player, ServerGamePacketListenerImpl listener) {
        this.bukkit = player;
        this.connection = listener;
    }

    /** Returns the Bukkit player. */
    public CraftPlayer getBukkitEntity() {
        return bukkit;
    }

    /** Brings the synched data level once per tick, for plugins that read the field. */
    public void catchUp() {
        int tick = Bukkit.getCurrentTick();
        if (tick != syncedTick) {
            syncedTick = tick;
            getEntityData();
        }
    }

    /** Returns the synched data as clients have it, with what plugins set since on top. */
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

    /** Returns the name in the player list when a plugin set one. */
    public @Nullable Component getTabListDisplayName() {
        var list = bukkit.playerListName();
        return list.equals(text(bukkit.getName())) ? null : PaperAdventure.asVanilla(list);
    }

    /** Returns the order in the player list. */
    public int getTabListOrder() {
        return bukkit.getPlayerListOrder();
    }

    /** Returns the chat session. Rust keeps chat keys, so plugins get none. */
    public @Nullable RemoteChatSession getChatSession() {
        return null;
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
}
