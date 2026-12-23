package dev.magnetite.api;

/** A Bukkit server that offers the Magnetite API. */
public interface MagnetiteHost {

    /** Returns the root of every Magnetite service. */
    MagnetiteServer magnetite();
}
