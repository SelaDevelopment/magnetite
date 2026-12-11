package dev.magnetite.bridge.entity;

import org.bukkit.OfflinePlayer;
import org.bukkit.metadata.MetadataStoreBase;

/** Plugin metadata on players, keyed by account so it survives a rejoin like on Paper. */
@SuppressWarnings({"deprecation", "removal"})
public final class PlayerMetadataStore extends MetadataStoreBase<OfflinePlayer> {

    /** Creates an empty store. */
    public PlayerMetadataStore() {
    }

    @Override
    protected String disambiguate(OfflinePlayer player, String metadataKey) {
        return player.getUniqueId() + ":" + metadataKey;
    }
}
