// Magnetite class under the Paper name plugins look up. Not Paper or Mojang code.
package io.papermc.paper.configuration;

import org.bukkit.Bukkit;

/** The server wide Paper settings plugins read. */
public class GlobalConfiguration {

    private static final GlobalConfiguration INSTANCE = new GlobalConfiguration();

    /** How players come through a proxy. */
    public Proxies proxies = new Proxies();

    /** Creates the settings of this server. */
    public GlobalConfiguration() {
    }

    /** Returns the settings. */
    public static GlobalConfiguration get() {
        return INSTANCE;
    }

    private static boolean forwards(String mode) {
        return mode.equals(System.getProperty("magnetite.proxy"));
    }

    /** The settings of each kind of proxy. */
    public static class Proxies {

        /** The legacy forwarding. */
        public BungeeCord bungeeCord = new BungeeCord();
        /** The modern forwarding. */
        public Velocity velocity = new Velocity();

        /** Creates the settings of this server. */
        public Proxies() {
        }

        /** Tells whether the server or its proxy checks accounts. */
        public boolean isProxyOnlineMode() {
            return Bukkit.getServer().getServerConfig().isProxyOnlineMode();
        }
    }

    /** The legacy forwarding. */
    public static class BungeeCord {

        /** Whether the server uses it. */
        public boolean enabled = forwards("bungeecord");
        /** Whether the proxy checks accounts. */
        public boolean onlineMode = true;

        /** Creates the settings of this server. */
        public BungeeCord() {
        }
    }

    /** The modern forwarding. */
    public static class Velocity {

        /** Whether the server uses it. */
        public boolean enabled = forwards("velocity");
        /** Whether the proxy checks accounts. */
        public boolean onlineMode = true;

        /** Creates the settings of this server. */
        public Velocity() {
        }
    }
}
