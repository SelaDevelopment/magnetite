package dev.magnetite.bridge.entity;

import com.destroystokyo.paper.ClientOption;
import com.destroystokyo.paper.profile.PlayerProfile;
import dev.magnetite.bridge.Wire;
import io.papermc.paper.connection.PlayerConfigurationConnection;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;
import java.util.UUID;
import net.kyori.adventure.audience.Audience;
import net.kyori.adventure.dialog.DialogLike;
import net.kyori.adventure.resource.ResourcePackRequest;
import org.bukkit.Bukkit;
import org.bukkit.NamespacedKey;
import org.bukkit.ServerLinks;
import org.bukkit.plugin.Plugin;
import org.bukkit.plugin.messaging.StandardMessenger;
import org.jspecify.annotations.Nullable;

/** A connection in the configuration phase. */
public final class ConfiguringConnection extends PendingConnection implements PlayerConfigurationConnection {

    private static final int UI = 0;
    private static final int TRANSFER = 1;
    private static final int STORE_COOKIE = 2;
    private static final int MESSAGE = 5;
    private static final int RESET_CHAT = 6;
    private static final int RETURN = 7;
    private static final int DIALOG = 8;

    private static final int MAX_COOKIE = 5120;

    private final PackAudience audience = new PackAudience();
    private final PlayerPacks packs = new PlayerPacks(audience, this::isConnected,
            (kind, record) -> order(UI, new Wire.Writer().i32(kind).bytes(record)));
    private volatile String brand;
    private volatile Map<ClientOption<?>, Object> options;
    private volatile Set<String> channels = Set.of();

    private ConfiguringConnection(Caller caller, String brand, Map<ClientOption<?>, Object> options) {
        super(caller);
        this.brand = brand;
        this.options = options;
    }

    /** Takes what clients send before the join. */
    public interface Listener {

        /** Handles a click on a custom action with its payload as text and as bytes. */
        void click(ConfiguringConnection connection, String name, @Nullable String snbt, byte @Nullable [] nbt);

        /** Handles a plugin message. */
        void message(ConfiguringConnection connection, String channel, byte[] data);
    }

    /** Reads a connection that is being configured. */
    public static ConfiguringConnection open(Wire.Reader in) {
        Caller caller = Caller.read(in);
        String brand = in.text();
        Map<ClientOption<?>, Object> options = ClientOptions.all(in.text(), in.i32(), in.i32(), in.i32() != 0,
                in.i32(), in.i32(), in.i32() != 0, in.i32() != 0, in.i32());
        Set<String> channels = new HashSet<>();
        for (int left = in.i32(); left > 0; left--) {
            channels.add(in.text());
        }
        ConfiguringConnection now = of(caller.id()) instanceof ConfiguringConnection known ? known
                : begin(new ConfiguringConnection(caller, brand, options));
        now.brand = brand;
        now.options = options;
        now.channels = Set.copyOf(channels);
        return now;
    }

    @Override
    void packAnswer(UUID pack, int action) {
        packs.answer(pack, action);
    }

    @Override
    public Audience getAudience() {
        return audience;
    }

    @Override
    public PlayerProfile getProfile() {
        return caller.profile().clone();
    }

    @Override
    public void clearChat() {
        order(RESET_CHAT, new Wire.Writer());
    }

    /** Lets a player who came back from the game join again. Does nothing before the first join. */
    @Override
    public void completeReconfiguration() {
        order(RETURN, new Wire.Writer());
    }

    @Override
    public void sendReportDetails(Map<String, String> details) {
        packs.reportDetails(details);
    }

    @Override
    public void sendLinks(ServerLinks links) {
        packs.links(links);
    }

    @Override
    public void transfer(String target, int port) {
        order(TRANSFER, new Wire.Writer().text(target).i32(port));
    }

    @Override
    @SuppressWarnings("unchecked")
    public <T> T getClientOption(ClientOption<T> option) {
        return (T) options.get(option);
    }

    @Override
    public @Nullable String getClientBrandName() {
        return brand.isEmpty() ? null : brand;
    }

    @Override
    public void storeCookie(NamespacedKey key, byte[] value) {
        if (value.length > MAX_COOKIE) {
            throw new IllegalArgumentException("Cookie value too large, must be smaller than 5120 bytes");
        }
        order(STORE_COOKIE, new Wire.Writer().text(key.asString()).bytes(value));
    }

    @Override
    public void sendPluginMessage(Plugin source, String channel, byte[] message) {
        StandardMessenger.validatePluginMessage(Bukkit.getMessenger(), source, channel, message);
        // Clients only get messages on channels they listed.
        if (channels.contains(channel)) {
            String wire = StandardMessenger.validateAndCorrectChannel(channel);
            order(MESSAGE, new Wire.Writer().text(wire).bytes(message));
        }
    }

    @Override
    public Set<String> getListeningPluginChannels() {
        return channels;
    }

    /** What Adventure can show before the join. */
    private final class PackAudience implements Audience {

        @Override
        public void showDialog(DialogLike dialog) {
            order(DIALOG, PlayerApi.dialogRecord(dialog));
        }

        @Override
        public void closeDialog() {
            order(DIALOG, new Wire.Writer().i32(0));
        }

        @Override
        public void sendResourcePacks(ResourcePackRequest request) {
            packs.send(request);
        }

        @Override
        public void removeResourcePacks(UUID pack, UUID... others) {
            packs.pop(pack);
            for (UUID other : others) {
                packs.pop(other);
            }
        }

        @Override
        public void clearResourcePacks() {
            packs.pop(null);
        }
    }
}
