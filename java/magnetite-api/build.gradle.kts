plugins {
    `maven-publish`
}

description = "Magnetite's public Java extension API, layered on top of paper-api."

dependencies {
    // Plugins compile against paper-api. We re-export it.
    api("io.papermc.paper:paper-api:${property("paperApiVersion")}")
    // JSpecify nullness annotations.
    compileOnlyApi("org.jspecify:jspecify:1.0.1")
}

extensions.configure<JavaPluginExtension> {
    withJavadocJar()
}

tasks.withType<JavaCompile>().configureEach {
    options.compilerArgs.add("-Werror")
}

tasks.withType<Javadoc>().configureEach {
    (options as StandardJavadocDocletOptions).apply {
        // Docs stay one line each.
        addBooleanOption("Werror", true)
        windowTitle = "Magnetite API"
        docTitle = "Magnetite API ${project.version}"
        links(
            "https://docs.oracle.com/en/java/javase/25/docs/api/",
            "https://jd.papermc.io/paper/${project.property("paperApiVersion").toString().substringBefore(".build")}/",
            "https://jspecify.dev/docs/api/",
        )
    }
}

extensions.configure<PublishingExtension> {
    repositories {
        // The Pages workflow serves this folder as magnetite.rishon.systems/maven.
        maven {
            name = "site"
            url = uri(rootProject.file("../docs/book/maven"))
        }
    }
    publications {
        create<MavenPublication>("maven") {
            from(components["java"])
            pom {
                name.set("Magnetite API")
                description.set(project.description)
                licenses {
                    license {
                        name.set("GPL-3.0-only")
                        url.set("https://www.gnu.org/licenses/gpl-3.0.txt")
                    }
                }
            }
        }
    }
}
