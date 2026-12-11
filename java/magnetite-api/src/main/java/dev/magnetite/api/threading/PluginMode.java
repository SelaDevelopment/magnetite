package dev.magnetite.api.threading;

/** How Magnetite runs a plugin's code, read from its plugin descriptor at load. */
public enum PluginMode {
    /** Default. All code runs on the Server thread; tile events arrive by lease lending. */
    LEGACY,
    /** Declares folia-supported. Runs on worker threads under the region scheduler rules. */
    REGION_THREADED,
    /** Declares magnetite parallel-safe. Runs on worker threads. */
    PARALLEL_SAFE;

    /** Tells whether code in this mode runs directly on worker threads. */
    public boolean isParallel() {
        return this != LEGACY;
    }
}
