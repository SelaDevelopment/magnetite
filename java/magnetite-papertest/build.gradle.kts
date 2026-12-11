description = "A paper-plugin.yml plugin with a bootstrapper, a loader and Brigadier commands. Compiled against paper-api only."

// A tiny library the plugin loader puts on the plugin class path at startup.
val lib: SourceSet by sourceSets.creating

dependencies {
    compileOnly("io.papermc.paper:paper-api:${property("paperApiVersion")}")
    compileOnly(lib.output)
}

val libJar by tasks.registering(Jar::class) {
    archiveFileName.set("papertest-lib.jar")
    destinationDirectory.set(layout.buildDirectory.dir("libjar"))
    from(lib.output)
}

tasks.withType<JavaCompile>().configureEach {
    options.compilerArgs.add("-Werror")
}

tasks.named<ProcessResources>("processResources") {
    val props = mapOf("version" to project.version.toString())
    inputs.properties(props)
    filesMatching("paper-plugin.yml") {
        expand(props)
    }
    from(libJar) {
        into("lib")
    }
}
