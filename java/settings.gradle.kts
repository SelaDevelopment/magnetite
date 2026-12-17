rootProject.name = "magnetite-java"

include(
    "magnetite-api",        // public extension API on top of paper-api
    "magnetite-apigen",     // generates the abstract API bases compiled into magnetite-bridge
    "magnetite-bridge",     // Bukkit API implementation
    "magnetite-extractor",  // dumps vanilla data from the local 26.4.1 jar into ../generated
    "magnetite-oracle",     // golden packet bytes from vanilla StreamCodecs
)
