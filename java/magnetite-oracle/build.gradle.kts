description = "Golden packet bytes from vanilla codecs for Rust protocol tests."

plugins { application }

@Suppress("UNCHECKED_CAST")
val vanilla = rootProject.extra["vanillaClasspath"] as FileCollection

dependencies {
    implementation(project(":magnetite-extractor"))
    compileOnly(vanilla)
    runtimeOnly(vanilla)
}

application {
    mainClass.set("dev.magnetite.oracle.Oracle")
}

tasks.named<JavaExec>("run") {
    workingDir = rootProject.projectDir.resolve("../generated")
    args = listOf(rootProject.projectDir.resolve("../generated/oracle").absolutePath)
    jvmArgs("-Xmx4g")
}

// The vanilla jar references annotation classes that are not on the class path.
tasks.withType<JavaCompile>().configureEach {
    options.compilerArgs.addAll(listOf("-Xlint:-classfile", "-Xlint:-removal", "-XDignore.symbol.file"))
}
