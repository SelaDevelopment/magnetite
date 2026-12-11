// Shared configuration for all Magnetite Java modules.
subprojects {
    apply(plugin = "java-library")

    group = "dev.magnetite"
    version = "0.1.0-SNAPSHOT"

    repositories {
        mavenCentral()
        maven("https://repo.papermc.io/repository/maven-public/")
    }

    extensions.configure<JavaPluginExtension> {
        toolchain.languageVersion.set(JavaLanguageVersion.of(25))
        withSourcesJar()
    }

    tasks.withType<JavaCompile>().configureEach {
        options.encoding = "UTF-8"
        options.release.set(25)
        options.compilerArgs.addAll(listOf("-Xlint:all,-processing,-serial", "-parameters"))
    }

    tasks.withType<Javadoc>().configureEach {
        (options as StandardJavadocDocletOptions).apply {
            encoding = "UTF-8"
            addBooleanOption("Xdoclint:all,-missing", true)
            addStringOption("Xmaxwarns", "10000")
        }
    }
}

// The vanilla jar and its libraries are never committed. They are unpacked by cargo xtask extract.
extra["vanillaClasspath"] = files(
    "../generated/lib/server.jar",
) + fileTree("../generated/bundler/libraries") { include("**/*.jar") }
