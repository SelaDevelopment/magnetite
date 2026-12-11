rootProject.name = "magnetite-java"

include(
    "magnetite-api",        // public extension API on top of paper-api
    "magnetite-apigen",     // generates the abstract API bases compiled into magnetite-bridge
    "magnetite-bridge",     // Bukkit API implementation
    "magnetite-testplugin", // plain Bukkit plugin that exercises the bridge
    "magnetite-papertest",  // paper-plugin.yml plugin with a bootstrapper, loader and Brigadier commands
    "magnetite-extractor",  // dumps vanilla data from the local 26.3 jar into ../generated
    "magnetite-oracle",     // golden packet bytes from vanilla StreamCodecs
)
