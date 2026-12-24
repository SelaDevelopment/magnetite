package dev.magnetite.api.threading;

/** How Magnetite runs a plugin's code. Every plugin runs in the legacy mode today. */
public enum PluginMode {
    /** Default. All code runs on the Server thread; tile events arrive by lease lending. */
    LEGACY,
    /** Runs on worker threads under the region scheduler rules. No plugin gets this mode yet. */
    REGION_THREADED,
    /** Runs on worker threads. No plugin gets this mode yet. */
    PARALLEL_SAFE;

    /** Tells whether code in this mode runs directly on worker threads. */
    public boolean isParallel() {
        return this != LEGACY;
    }
}
