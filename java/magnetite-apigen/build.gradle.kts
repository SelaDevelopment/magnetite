description = "Generates abstract Bukkit API base classes for magnetite-bridge by reflection over paper-api."

dependencies {
    // Reflected over at generation time, never linked against.
    runtimeOnly("io.papermc.paper:paper-api:${property("paperApiVersion")}")
}

tasks.withType<JavaCompile>().configureEach {
    options.compilerArgs.add("-Werror")
}
