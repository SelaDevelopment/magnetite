// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit;

import dev.magnetite.bridge.entity.MagnetiteOfflinePlayer;
import dev.magnetite.bridge.entity.OfflinePlayerStore;
import dev.magnetite.bridge.server.MagnetiteServer;
import java.util.UUID;
import net.minecraft.server.players.NameAndId;
import org.jspecify.annotations.Nullable;

/** An account that may be offline under its CraftBukkit name. */
public class CraftOfflinePlayer extends MagnetiteOfflinePlayer {

    /** The name a plugin gave the account. */
    private final @Nullable String given;

    /** Creates the account of a name and id. */
    protected CraftOfflinePlayer(CraftServer server, NameAndId account) {
        super(server, server.accounts(), account.id());
        this.given = account.name();
    }

    /** Creates an account the server knows. */
    public CraftOfflinePlayer(MagnetiteServer server, OfflinePlayerStore store, UUID uuid) {
        super(server, store, uuid);
        this.given = null;
    }

    @Override
    public @Nullable String getName() {
        String known = super.getName();
        return known == null ? given : known;
    }
}
