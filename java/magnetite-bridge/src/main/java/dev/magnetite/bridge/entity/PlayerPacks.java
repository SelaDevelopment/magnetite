package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.Abi;
import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.server.MagnetiteServerLinks;
import dev.magnetite.bridge.server.Text;
import java.nio.charset.StandardCharsets;
import java.util.HexFormat;
import java.util.Iterator;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import net.kyori.adventure.resource.ResourcePackCallback;
import net.kyori.adventure.resource.ResourcePackInfo;
import net.kyori.adventure.resource.ResourcePackRequest;
import net.kyori.adventure.resource.ResourcePackStatus;
import net.kyori.adventure.text.Component;
import org.bukkit.ServerLinks;
import org.bukkit.event.player.PlayerResourcePackStatusEvent;
import org.jspecify.annotations.Nullable;

/** Resource packs, server links and report details of one player, like CraftPlayer. */
final class PlayerPacks {

    private static final int MAX_HASH = 40;
    private static final int MAX_URL = 32767;
    private static final int MAX_DETAILS = 32;
    private static final int MAX_DETAIL_KEY = 128;
    private static final int MAX_DETAIL_VALUE = 4096;

    private final MagnetitePlayer player;
    private final Map<UUID, ResourcePackCallback> callbacks = new ConcurrentHashMap<>();
    private volatile PlayerResourcePackStatusEvent.@Nullable Status status;

    PlayerPacks(MagnetitePlayer player) {
        this.player = player;
    }

    /** The id CraftPlayer gives a pack set by url alone, the name based UUID of the url. */
    static UUID idOf(String url) {
        return UUID.nameUUIDFromBytes(url.getBytes(StandardCharsets.UTF_8));
    }

    /** Turns a SHA-1 hash into the lower case hex text of the packet, empty for none. */
    static String hex(byte @Nullable [] hash) {
        if (hash == null) {
            return "";
        }
        if (hash.length != 20) {
            throw new IllegalArgumentException("Resource pack hash should be 20 bytes long but was " + hash.length);
        }
        return HexFormat.of().formatHex(hash);
    }

    /** Offers a pack, removing the others first when asked, like handlePushResourcePack. */
    void push(UUID id, String url, String hash, boolean required, @Nullable Component prompt, boolean replace) {
        if (url.length() > MAX_URL) {
            throw new IllegalArgumentException("Resource pack URL is too long");
        }
        if (hash.length() > MAX_HASH) {
            throw new IllegalArgumentException("Hash is too long (max " + MAX_HASH + ", was " + hash.length() + ")");
        }
        if (!player.isOnline()) {
            return;
        }
        if (replace) {
            pop(null);
        }
        Wire.Writer w = new Wire.Writer().i64(id.getMostSignificantBits()).i64(id.getLeastSignificantBits());
        w.text(url).text(hash).i32(required ? 1 : 0).text(prompt == null ? "" : Text.toJson(prompt));
        Native.sendUi(player.id(), Abi.UI_PACK_PUSH, w.toBytes());
    }

    /** Offers the packs of an Adventure request, the prompt going with the last one like Paper. */
    void send(ResourcePackRequest request) {
        if (!player.isOnline()) {
            return;
        }
        if (request.replace()) {
            pop(null);
        }
        Iterator<ResourcePackInfo> it = request.packs().iterator();
        while (it.hasNext()) {
            ResourcePackInfo pack = it.next();
            push(pack.id(), pack.uri().toASCIIString(), pack.hash(), request.required(),
                    it.hasNext() ? null : request.prompt(), false);
            if (request.callback() != ResourcePackCallback.noOp()) {
                callbacks.put(pack.id(), request.callback());
            }
        }
    }

    /** Removes one pack, or all of them for null. */
    void pop(@Nullable UUID id) {
        if (!player.isOnline()) {
            return;
        }
        Wire.Writer w = new Wire.Writer().i32(id == null ? 0 : 1);
        if (id != null) {
            w.i64(id.getMostSignificantBits()).i64(id.getLeastSignificantBits());
        }
        Native.sendUi(player.id(), Abi.UI_PACK_POP, w.toBytes());
    }

    /** Records the client answer and runs the pack callback, dropping it once final like Paper. */
    PlayerResourcePackStatusEvent.@Nullable Status answer(UUID id, int action) {
        PlayerResourcePackStatusEvent.Status[] all = PlayerResourcePackStatusEvent.Status.values();
        if (action < 0 || action >= all.length) {
            return null;
        }
        PlayerResourcePackStatusEvent.Status answer = all[action];
        boolean last = answer != PlayerResourcePackStatusEvent.Status.ACCEPTED
                && answer != PlayerResourcePackStatusEvent.Status.DOWNLOADED;
        ResourcePackCallback callback = last ? callbacks.remove(id) : callbacks.get(id);
        if (callback != null) {
            callback.packEventReceived(id, ResourcePackStatus.valueOf(answer.name()), player);
        }
        status = answer;
        return answer;
    }

    /** Returns the last answer of the client, or null before any. */
    PlayerResourcePackStatusEvent.@Nullable Status status() {
        return status;
    }

    /** Sends server links to this player. */
    void links(ServerLinks links) {
        if (player.isOnline()) {
            Native.sendUi(player.id(), Abi.UI_LINKS, MagnetiteServerLinks.record(links));
        }
    }

    /** Sends details the client adds to crash reports, within the vanilla codec limits. */
    void reportDetails(Map<String, String> details) {
        if (details.size() > MAX_DETAILS) {
            throw new IllegalArgumentException("Too many report details, max " + MAX_DETAILS);
        }
        Wire.Writer w = new Wire.Writer().i32(details.size());
        for (Map.Entry<String, String> e : details.entrySet()) {
            if (e.getKey().length() > MAX_DETAIL_KEY || e.getValue().length() > MAX_DETAIL_VALUE) {
                throw new IllegalArgumentException("Report detail " + e.getKey() + " is too long");
            }
            w.text(e.getKey()).text(e.getValue());
        }
        if (player.isOnline()) {
            Native.sendUi(player.id(), Abi.UI_REPORT_DETAILS, w.toBytes());
        }
    }
}
