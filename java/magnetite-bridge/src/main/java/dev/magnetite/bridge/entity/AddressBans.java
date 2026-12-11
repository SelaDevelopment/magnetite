package dev.magnetite.bridge.entity;

import com.google.common.net.InetAddresses;
import dev.magnetite.bridge.Abi;
import java.net.InetAddress;
import org.bukkit.ban.IpBanList;
import org.jspecify.annotations.Nullable;

/** The banned addresses list. Targets are IP literals, never resolved through DNS. */
@SuppressWarnings({"deprecation", "removal"})
final class AddressBans extends AccountBans<InetAddress> implements IpBanList {

    AddressBans(OfflinePlayerStore store) {
        super(store, Abi.LIST_BANNED_IPS);
    }

    @Override
    String key(InetAddress target) {
        return target.getHostAddress();
    }

    @Override
    @Nullable String key(String target) {
        InetAddress address = parse(target);
        return address == null ? null : address.getHostAddress();
    }

    @Override
    @Nullable InetAddress parse(String target) {
        return InetAddresses.isInetAddress(target) ? InetAddresses.forString(target) : null;
    }

    @Override
    @Nullable InetAddress target(String[] record) {
        return parse(record[OfflinePlayerStore.TARGET]);
    }

    @Override
    @Nullable String name(InetAddress target) {
        return null;
    }

    @Override
    String display(String[] record) {
        return record[OfflinePlayerStore.TARGET];
    }
}
