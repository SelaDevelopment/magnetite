package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.Abi;
import java.util.Date;
import org.bukkit.BanEntry;
import org.jspecify.annotations.Nullable;

/** One ban list record. Setters change this copy, save writes it back through Rust. */
@SuppressWarnings({"deprecation", "removal"})
final class AccountBanEntry<T> implements BanEntry<T> {

    private final OfflinePlayerStore store;
    private final int list;
    private final String[] record;
    private final T target;
    private final String display;

    AccountBanEntry(OfflinePlayerStore store, int list, String[] record, T target, String display) {
        this.store = store;
        this.list = list;
        this.record = record.clone();
        this.target = target;
        this.display = display;
    }

    @Override
    public String getTarget() {
        return display;
    }

    @Override
    public T getBanTarget() {
        return target;
    }

    @Override
    public synchronized Date getCreated() {
        Date created = OfflinePlayerStore.parseDate(record[OfflinePlayerStore.CREATED]);
        return created != null ? created : new Date(0);
    }

    @Override
    public synchronized void setCreated(Date created) {
        record[OfflinePlayerStore.CREATED] = OfflinePlayerStore.formatDate(created);
    }

    @Override
    public synchronized String getSource() {
        return record[OfflinePlayerStore.SOURCE];
    }

    @Override
    public synchronized void setSource(String source) {
        record[OfflinePlayerStore.SOURCE] = source;
    }

    @Override
    public synchronized @Nullable Date getExpiration() {
        return OfflinePlayerStore.parseDate(record[OfflinePlayerStore.EXPIRES]);
    }

    @Override
    public synchronized void setExpiration(@Nullable Date expiration) {
        record[OfflinePlayerStore.EXPIRES] = OfflinePlayerStore.formatDate(expiration);
    }

    @Override
    public synchronized @Nullable String getReason() {
        String reason = record[OfflinePlayerStore.REASON];
        return reason.isEmpty() ? null : reason;
    }

    @Override
    public synchronized void setReason(@Nullable String reason) {
        record[OfflinePlayerStore.REASON] = reason == null ? "" : reason;
    }

    @Override
    public synchronized void save() {
        store.edit(list, Abi.LIST_ADD, record);
    }

    @Override
    public synchronized void remove() {
        store.edit(list, Abi.LIST_REMOVE, record);
    }

    @Override
    public String toString() {
        return "BanEntry[" + display + "]";
    }
}
