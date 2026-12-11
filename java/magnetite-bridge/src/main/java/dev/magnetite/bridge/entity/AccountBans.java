package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.Abi;
import java.time.Duration;
import java.time.Instant;
import java.util.Date;
import java.util.LinkedHashSet;
import java.util.Set;
import org.bukkit.BanEntry;
import org.bukkit.BanList;
import org.jspecify.annotations.Nullable;

/** A Bukkit ban list over one Rust account list. Entries whose ban expired count as absent. */
@SuppressWarnings({"deprecation", "removal"})
abstract class AccountBans<T> implements BanList<T> {

    private static final String SOURCE = "(Unknown)";
    private static final String REASON = "Banned by an operator.";

    final OfflinePlayerStore store;
    private final int list;

    AccountBans(OfflinePlayerStore store, int list) {
        this.store = store;
        this.list = list;
    }

    /** Returns the first record field of a target. */
    abstract String key(T target);

    /** Returns the first record field for a target given as text. */
    abstract @Nullable String key(String target);

    /** Turns text into a target. */
    abstract @Nullable T parse(String target);

    abstract @Nullable T target(String[] record);

    /** Returns the name field for a target. */
    abstract @Nullable String name(T target);

    /** Returns the text Bukkit shows as the target of a record. */
    abstract String display(String[] record);

    private @Nullable BanEntry<T> entry(String @Nullable [] record) {
        if (record == null || !OfflinePlayerStore.active(record)) {
            return null;
        }
        T target = target(record);
        return target == null ? null : new AccountBanEntry<>(store, list, record, target, display(record));
    }

    @Override
    @SuppressWarnings("unchecked")
    public <E extends BanEntry<? super T>> @Nullable E getBanEntry(String target) {
        String key = key(target);
        return key == null ? null : (E) entry(store.find(list, key));
    }

    @Override
    public @Nullable BanEntry<T> getBanEntry(T target) {
        return entry(store.find(list, key(target)));
    }

    @Override
    @SuppressWarnings("unchecked")
    public <E extends BanEntry<? super T>> @Nullable E addBan(String target, @Nullable String reason,
            @Nullable Date expires, @Nullable String source) {
        T value = parse(target);
        return value == null ? null : (E) addBan(value, reason, expires, source);
    }

    @Override
    public BanEntry<T> addBan(T target, @Nullable String reason, @Nullable Date expires, @Nullable String source) {
        String[] record = OfflinePlayerStore.record(key(target), name(target), "", source == null ? SOURCE : source,
                reason == null ? REASON : reason);
        record[OfflinePlayerStore.EXPIRES] = OfflinePlayerStore.formatDate(expires);
        store.edit(list, Abi.LIST_ADD, record);
        return new AccountBanEntry<>(store, list, record, target, display(record));
    }

    @Override
    public BanEntry<T> addBan(T target, @Nullable String reason, @Nullable Instant expires, @Nullable String source) {
        return addBan(target, reason, expires == null ? null : Date.from(expires), source);
    }

    @Override
    public BanEntry<T> addBan(T target, @Nullable String reason, @Nullable Duration duration, @Nullable String source) {
        return addBan(target, reason, duration == null ? null : Date.from(Instant.now().plus(duration)), source);
    }

    @Override
    @SuppressWarnings({"rawtypes", "unchecked"})
    public Set<BanEntry> getBanEntries() {
        return new LinkedHashSet<>(getEntries());
    }

    @Override
    @SuppressWarnings("unchecked")
    public <E extends BanEntry<? super T>> Set<E> getEntries() {
        Set<E> out = new LinkedHashSet<>();
        for (String[] record : store.records(list)) {
            BanEntry<T> entry = entry(record);
            if (entry != null) {
                out.add((E) entry);
            }
        }
        return out;
    }

    @Override
    public boolean isBanned(T target) {
        return getBanEntry(target) != null;
    }

    @Override
    public boolean isBanned(String target) {
        String key = key(target);
        return key != null && entry(store.find(list, key)) != null;
    }

    @Override
    public void pardon(T target) {
        store.edit(list, Abi.LIST_REMOVE, OfflinePlayerStore.record(key(target), null, "", null, null));
    }

    @Override
    public void pardon(String target) {
        String key = key(target);
        if (key != null) {
            store.edit(list, Abi.LIST_REMOVE, OfflinePlayerStore.record(key, null, "", null, null));
        }
    }
}
