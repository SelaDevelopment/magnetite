package dev.magnetite.bridge.server;

import dev.magnetite.bridge.Abi;
import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.Wire;
import java.net.URI;
import java.net.URISyntaxException;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Objects;
import net.kyori.adventure.text.Component;
import org.bukkit.ServerLinks;
import org.jspecify.annotations.Nullable;

/** Server links. */
public final class MagnetiteServerLinks implements ServerLinks {

    private static volatile @Nullable MagnetiteServerLinks live;

    private final boolean server;
    private final List<Link> links;

    private MagnetiteServerLinks(boolean server, List<Link> links) {
        this.server = server;
        this.links = new ArrayList<>(links);
    }

    /** Returns the live links. */
    public static MagnetiteServerLinks live(String bugReportLink) {
        MagnetiteServerLinks l = live;
        if (l == null) {
            synchronized (MagnetiteServerLinks.class) {
                l = live;
                if (l == null) {
                    List<Link> start = new ArrayList<>();
                    URI uri = bugReportLink.isEmpty() ? null : untrusted(bugReportLink);
                    if (uri != null) {
                        start.add(Link.known(Type.REPORT_BUG, uri));
                    }
                    l = new MagnetiteServerLinks(true, start);
                    live = l;
                }
            }
        }
        return l;
    }

    // Only http and https links pass.
    private static @Nullable URI untrusted(String link) {
        try {
            URI uri = new URI(link);
            String scheme = uri.getScheme();
            if (scheme != null && List.of("http", "https").contains(scheme.toLowerCase(Locale.ROOT))) {
                return uri;
            }
        } catch (URISyntaxException e) {
            // Vanilla logs the bad link and starts without it.
        }
        return null;
    }

    /** Reads links of a UI links record. */
    static MagnetiteServerLinks read(Wire.Reader in) {
        int n = in.i32();
        List<Link> links = new ArrayList<>();
        Type[] types = Type.values();
        for (int i = 0; i < n; i++) {
            int type = in.i32();
            String label = in.text();
            URI url = URI.create(in.text());
            links.add(type >= 0 && type < types.length ? Link.known(types[type], url)
                    : new Link(null, label.isEmpty() ? Component.empty() : Text.fromJson(label), url));
        }
        return new MagnetiteServerLinks(false, links);
    }

    /** Encodes links as the UI links record of the ABI. */
    public static byte[] record(ServerLinks links) {
        List<ServerLink> all = links.getLinks();
        Wire.Writer w = new Wire.Writer().i32(all.size());
        for (ServerLink link : all) {
            Type type = link.getType();
            w.i32(type == null ? -1 : type.ordinal());
            w.text(type == null ? Text.toJson(link.displayName()) : "");
            w.text(link.getUrl().toString());
        }
        return w.toBytes();
    }

    @Override
    public synchronized @Nullable ServerLink getLink(Type type) {
        Objects.requireNonNull(type, "type");
        for (Link link : links) {
            if (link.type() == type) {
                return link;
            }
        }
        return null;
    }

    @Override
    public synchronized List<ServerLink> getLinks() {
        return List.copyOf(links);
    }

    @Override
    public synchronized ServerLink setLink(Type type, URI url) {
        ServerLink old = getLink(type);
        if (old != null) {
            removeLink(old);
        }
        return addLink(type, url);
    }

    @Override
    public ServerLink addLink(Type type, URI url) {
        Objects.requireNonNull(type, "type");
        return add(Link.known(type, Objects.requireNonNull(url, "url")));
    }

    @Override
    public ServerLink addLink(Component displayName, URI url) {
        return add(new Link(null, Objects.requireNonNull(displayName, "displayName"), Objects.requireNonNull(url, "url")));
    }

    @Override
    @Deprecated
    public ServerLink addLink(String displayName, URI url) {
        return addLink(Text.fromLegacy(Objects.requireNonNull(displayName, "displayName")), url);
    }

    @Override
    public synchronized boolean removeLink(ServerLink link) {
        boolean removed = links.remove(link);
        changed();
        return removed;
    }

    @Override
    public synchronized ServerLinks copy() {
        return new MagnetiteServerLinks(false, links);
    }

    private synchronized Link add(Link link) {
        links.add(link);
        changed();
        return link;
    }

    // The live links reach Rust at once.
    private void changed() {
        if (server) {
            Native.sendUi(-1, Abi.UI_LINKS, record(this));
        }
    }

    /** One link. */
    record Link(@Nullable Type type, Component name, URI url) implements ServerLink {

        static Link known(Type type, URI url) {
            return new Link(type, Component.translatable("known_server_link." + type.name().toLowerCase(Locale.ROOT)), url);
        }

        @Override
        public @Nullable Type getType() {
            return type;
        }

        @Override
        public Component displayName() {
            return name;
        }

        @Override
        @Deprecated
        public String getDisplayName() {
            return Text.toLegacy(name);
        }

        @Override
        public URI getUrl() {
            return url;
        }
    }
}
