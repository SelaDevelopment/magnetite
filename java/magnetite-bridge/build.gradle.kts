import java.util.concurrent.atomic.AtomicInteger
import org.gradle.api.tasks.testing.logging.TestExceptionFormat

description = "Magnetite's implementation of the Bukkit/Paper API, backed by the Rust server via FFM."

// Interfaces that get a generated abstract base and the class it extends.
val apiBases = listOf(
    "org.bukkit.Server" to "AbstractServer",
    "org.bukkit.entity.Player" to "AbstractPlayer<org.bukkit.craftbukkit.entity.CraftLivingEntity",
    "org.bukkit.World" to "AbstractWorld",
    "org.bukkit.plugin.PluginManager" to "AbstractPluginManager",
    "org.bukkit.plugin.PluginLoader" to "AbstractPluginLoader",
    "org.bukkit.scheduler.BukkitScheduler" to "AbstractScheduler",
    "org.bukkit.command.ConsoleCommandSender" to "AbstractConsoleSender",
    "io.papermc.paper.InternalAPIBridge" to "AbstractInternalApiBridge",
    "org.bukkit.OfflinePlayer" to "AbstractOfflinePlayer",
    "org.bukkit.UnsafeValues" to "AbstractUnsafeValues",
    "com.destroystokyo.paper.profile.PlayerProfile" to "AbstractPlayerProfile",
    "org.bukkit.inventory.ItemType" to "AbstractItemType",
    "org.bukkit.block.BlockType" to "AbstractBlockType",
    "org.bukkit.inventory.ItemFactory" to "AbstractItemFactory",
    "org.bukkit.scoreboard.ScoreboardManager" to "AbstractScoreboardManager",
    "org.bukkit.scoreboard.Scoreboard" to "AbstractScoreboard",
    "org.bukkit.scoreboard.Objective" to "AbstractObjective",
    "org.bukkit.scoreboard.Team" to "AbstractTeam",
    "org.bukkit.scoreboard.Score" to "AbstractScore",
    "org.bukkit.inventory.Inventory" to "AbstractInventory",
    "org.bukkit.inventory.PlayerInventory" to "AbstractPlayerInventory",
    "org.bukkit.help.HelpMap" to "AbstractHelpMap",
    "org.bukkit.WorldBorder" to "AbstractWorldBorder",
    "org.bukkit.Chunk" to "AbstractChunk",
    "org.bukkit.block.Block" to "AbstractBlock",
    "org.bukkit.generator.LimitedRegion" to "AbstractLimitedRegion",
    // Forwarding bases hand every call to one method.
    listOf("SkullMeta", "Damageable", "Repairable", "BlockDataMeta")
        .joinToString("+") { "org.bukkit.inventory.meta.$it" } to "ForwardingSkullMeta:forward",
    "org.bukkit.block.Skull" to "ForwardingSkull:forward",
    "org.bukkit.inventory.Inventory" to "ForwardingInventory:forward",
)
val apiBasePackage = "dev.magnetite.bridge.base"

// Mojang authlib is proprietary.
repositories {
    exclusiveContent {
        forRepository {
            maven("https://libraries.minecraft.net") {
                name = "minecraftLibraries"
            }
        }
        filter {
            includeModule("com.mojang", "authlib")
        }
    }
}

val vanillaServer = rootProject.layout.projectDirectory.file("../generated/lib/server.jar").asFile
val vanillaLibraries = rootProject.layout.projectDirectory.dir("../generated/bundler/libraries").asFile

val apiGen: Configuration by configurations.creating {
    isCanBeConsumed = false
}

dependencies {
    implementation(project(":magnetite-api"))
    // The version the 26.4.1 version manifest lists.
    compileOnly("com.mojang:authlib:13.0.85") {
        isTransitive = false
    }
    testCompileOnly("com.mojang:authlib:13.0.85") {
        isTransitive = false
    }
    // Mojang's server jar from cargo xtask extract.
    compileOnly(files(vanillaServer))
    compileOnly(fileTree(vanillaLibraries) {
        include("**/datafixerupper-*.jar", "**/logging-*.jar")
    })
    // Paper logs with Log4j and plugins add filters and appenders to it.
    implementation("org.apache.logging.log4j:log4j-core:2.26.1")
    runtimeOnly("org.apache.logging.log4j:log4j-slf4j2-impl:2.26.1")
    // Paper ships the SQLite driver on its class path and plugins open it.
    runtimeOnly("org.xerial:sqlite-jdbc:3.55.0.0")
    // Paper ships the MySQL driver too.
    runtimeOnly("com.mysql:mysql-connector-j:26.10.0")
    // Paper ships json-simple on the server class path and older plugins use it.
    runtimeOnly("com.googlecode.json-simple:json-simple:1.1.1") {
        isTransitive = false
    }
    // Paper ships the old commons-lang next to commons-lang3 and older plugins use it.
    runtimeOnly("commons-lang:commons-lang:2.6")
    // The version Mojang's 26.4.1 server needs.
    runtimeOnly("org.apache.commons:commons-lang3:3.22.0")
    // The version Mojang's 26.4.1 server needs for its login keys.
    runtimeOnly("commons-codec:commons-codec:1.23.0")

    // The Maven resolver pieces that paper-api brings at run time.
    implementation("org.apache.maven.resolver:maven-resolver-connector-basic:1.9.18")
    implementation("org.apache.maven.resolver:maven-resolver-transport-http:1.9.18")
    // Plexus Utils 4 no longer has the XML classes that read library files.
    runtimeOnly("org.codehaus.plexus:plexus-xml:4.2.2")
    constraints {
        // Older versions unpack archives outside the target folder.
        runtimeOnly("org.codehaus.plexus:plexus-utils:4.3.0")
    }
    // Apache 2.0 Netty for the per player channel facade. Paper ships it on its class path too.
    implementation("io.netty:netty-transport:4.2.22.Final")
    implementation("io.netty:netty-codec-base:4.2.22.Final")
    implementation("io.netty:netty-handler:4.2.22.Final")
    // Plugins with their own sockets ask these which system they run on.
    runtimeOnly("io.netty:netty-transport-classes-epoll:4.2.22.Final")
    runtimeOnly("io.netty:netty-transport-classes-kqueue:4.2.22.Final")
    // Paper ships these for its own use and plugins read them too.
    runtimeOnly("org.ow2.asm:asm-commons:9.11.1")
    runtimeOnly("commons-io:commons-io:2.22.0")
    runtimeOnly("io.leangen.geantyref:geantyref:2.0.1")

    apiGen(project(":magnetite-apigen"))

    testImplementation(platform("org.junit:junit-bom:6.1.3"))
    testImplementation("org.junit.jupiter:junit-jupiter")
    testCompileOnly(files(vanillaServer))
    testCompileOnly(fileTree(vanillaLibraries) { include("**/datafixerupper-*.jar") })
    testImplementation("org.junit.platform:junit-platform-launcher")
}

val generateApiBases by tasks.registering(JavaExec::class) {
    group = "build"
    description = "Generates the abstract Bukkit API bases into build/generated."
    val outDir = layout.buildDirectory.dir("generated/sources/apibase/java/main")
    val specs = apiBases.map { "${it.first}=${it.second}" }
    val pkg = apiBasePackage
    classpath = apiGen
    mainClass.set("dev.magnetite.apigen.ApiGen")
    inputs.property("bases", specs)
    inputs.property("package", pkg)
    outputs.dir(outDir)
    argumentProviders.add(CommandLineArgumentProvider { listOf(outDir.get().asFile.absolutePath, pkg) + specs })
    doFirst { outDir.get().asFile.deleteRecursively() }
}

// The Minecraft release of this branch.
val minecraftRelease: Map<String, String> = run {
    val text = rootProject.layout.projectDirectory.file("../Cargo.toml").asFile.readText()
    val header = "[workspace.metadata.minecraft]"
    if (header !in text) throw GradleException("the root Cargo.toml has no $header table")
    val table = text.substringAfter(header).substringBefore("\n[")
    listOf("version", "protocol", "data-version").associateWith { key ->
        Regex("""(?m)^\s*${Regex.escape(key)}\s*=\s*"?([^"\r\n]+?)"?\s*$""").find(table)?.groupValues?.get(1)
            ?: throw GradleException("$header in the root Cargo.toml has no $key")
    }
}

val generateMinecraftVersion by tasks.registering {
    group = "build"
    description = "Generates the Minecraft version constants from the root Cargo.toml."
    val outDir = layout.buildDirectory.dir("generated/sources/minecraft/java/main")
    val release = minecraftRelease
    val build = providers.environmentVariable("MAGNETITE_BUILD").map { it.toInt() }.orElse(0)
    inputs.property("release", release)
    inputs.property("build", build)
    outputs.dir(outDir)
    doLast {
        val file = outDir.get().file("dev/magnetite/bridge/server/MinecraftVersion.java").asFile
        file.parentFile.mkdirs()
        file.writeText(
            """
            |package dev.magnetite.bridge.server;
            |
            |/** The Minecraft release this build speaks, generated from the root Cargo.toml. */
            |public final class MinecraftVersion {
            |
            |    /** The version name players see. */
            |    public static final String NAME = "${release.getValue("version")}";
            |
            |    /** The network protocol version. */
            |    public static final int PROTOCOL = ${release.getValue("protocol")};
            |
            |    /** The world data version. */
            |    public static final int DATA = ${release.getValue("data-version")};
            |
            |    /** The number of the published build or zero. */
            |    public static final int BUILD = ${build.get()};
            |
            |    private MinecraftVersion() {
            |    }
            |}
            |""".trimMargin()
        )
    }
}

sourceSets.named("main") {
    java.srcDir(generateApiBases)
    java.srcDir(generateMinecraftVersion)
}

tasks.withType<JavaCompile>().configureEach {
    // The JOML jar behind the display API has old class files that javac warns about.
    options.compilerArgs.addAll(listOf("-Werror", "-Xlint:-classfile"))
}

tasks.named<Jar>("jar") {
    manifest {
        attributes(
            "Implementation-Title" to "Magnetite Bridge",
            "Implementation-Version" to project.version,
        )
    }
}

tasks.withType<Javadoc>().configureEach {
    (options as StandardJavadocDocletOptions).apply {
        // Docs stay one line each.
        addBooleanOption("Werror", true)
        windowTitle = "Magnetite Bridge"
        docTitle = "Magnetite Bridge ${project.version}"
        links(
            "https://docs.oracle.com/en/java/javase/25/docs/api/",
            "https://jspecify.dev/docs/api/",
        )
    }
}

// A marker GameProfile with nothing in it.
val authlibAbsent: SourceSet = sourceSets.create("authlibAbsent")

val authlibAbsentJar by tasks.registering(Jar::class) {
    group = "build"
    description = "Packs the marker that stands in for a missing Mojang authlib."
    archiveFileName.set("magnetite-authlib-absent.jar")
    destinationDirectory.set(layout.buildDirectory.dir("authlib-absent"))
    from(authlibAbsent.output)
}

dependencies {
    // Unit tests run like a server without authlib.
    testRuntimeOnly(authlibAbsent.output)
}

// Minecraft-free server classes Rust puts in front so plugins that look them up by name still work.
val vanillaAbsent: SourceSet = sourceSets.create("vanillaAbsent") {
    compileClasspath += sourceSets.main.get().output + sourceSets.main.get().compileClasspath
}

val vanillaAbsentJar by tasks.registering(Jar::class) {
    group = "build"
    description = "Packs the marker that stands in for missing Minecraft server classes."
    archiveFileName.set("magnetite-vanilla-absent.jar")
    destinationDirectory.set(layout.buildDirectory.dir("vanilla-absent"))
    from(vanillaAbsent.output)
}

// The server jar without its signature.
val vanillaUnsigned by tasks.registering(Zip::class) {
    archiveFileName.set("server-unsigned.jar")
    destinationDirectory.set(layout.buildDirectory.dir("vanilla"))
    from(zipTree(vanillaServer)) {
        exclude("META-INF/*.SF", "META-INF/*.RSA", "META-INF/*.DSA", "META-INF/*.EC")
    }
}

// Everything the Rust host puts on the class path.
val bundle by tasks.registering(Sync::class) {
    group = "distribution"
    description = "Copies the bridge jar and its runtime classpath into build/bundle."
    from(tasks.named("jar"))
    from(configurations.named("runtimeClasspath"))
    from(authlibAbsentJar) {
        into("fallback")
    }
    from(vanillaAbsentJar) {
        into("fallback")
    }
    into(layout.buildDirectory.dir("bundle"))
    // Release binaries embed this folder.
    doNotTrackState("the bundle must hold exactly the bridge jar and its runtime classpath")
}

// The bridge reads the keys of ciphers that plugins make.
val cipherOpens = listOf("javax.crypto", "com.sun.crypto.provider").map { "--add-opens=java.base/$it=ALL-UNNAMED" }

tasks.named<Test>("test") {
    useJUnitPlatform {
        excludeTags("vanilla")
    }
    // These name Minecraft classes in their methods.
    exclude("**/*VanillaTest*")
    // The markers come first.
    classpath = files(vanillaAbsent.output) + classpath
    val testClasspath: FileCollection = files(vanillaAbsent.output) + sourceSets.named("test").get().runtimeClasspath
    jvmArgs("--enable-native-access=ALL-UNNAMED")
    jvmArgs(cipherOpens)
    jvmArgumentProviders.add(CommandLineArgumentProvider {
        listOf("-Dmagnetite.test.classpath=" + testClasspath.asPath)
    })
    testLogging {
        events("passed", "failed", "skipped")
        showStandardStreams = true
        exceptionFormat = TestExceptionFormat.FULL
    }
}

// Tests with Mojang's server jar behind the bridge.
val testVanilla by tasks.registering(Test::class) {
    group = "verification"
    description = "Runs the tests tagged vanilla with Mojang's server jar on the class path."
    useJUnitPlatform {
        includeTags("vanilla")
    }
    val test = sourceSets.named("test").get()
    testClassesDirs = test.output.classesDirs
    dependsOn(vanillaUnsigned)
    val libs = fileTree(vanillaLibraries) {
        include("**/datafixerupper-*.jar", "**/logging-1.*.jar", "**/jtracy-*.jar", "**/commons-io-*.jar",
            "**/lz4-java-*.jar")
    }
    val authlib = fileTree(vanillaLibraries) { include("**/authlib-*.jar") }
    classpath = test.output + sourceSets.named("main").get().output + authlib + test.runtimeClasspath +
        files(vanillaUnsigned) + libs
    val payloads = rootProject.layout.projectDirectory.file("../generated/oracle/registry-payloads.bin").asFile
    jvmArgs(cipherOpens)
    jvmArgs("--enable-native-access=ALL-UNNAMED", "--add-opens=java.base/java.lang=ALL-UNNAMED",
        "-Dmagnetite.vanilla=true",
        "-Dmagnetite.test.registry-payloads=" + payloads.absolutePath)
    // A run without any test fails.
    val ran = AtomicInteger()
    afterTest(KotlinClosure2<TestDescriptor, TestResult, Any>({ _, _ -> ran.incrementAndGet() }))
    doLast {
        check(ran.get() > 0) { "No test is tagged vanilla" }
    }
    testLogging {
        events("passed", "failed", "skipped")
        showStandardStreams = true
        exceptionFormat = TestExceptionFormat.FULL
    }
}
