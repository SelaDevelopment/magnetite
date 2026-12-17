description = "Dumps vanilla 26.4.1 data into the generated folder."

plugins { application }

@Suppress("UNCHECKED_CAST")
val vanilla = rootProject.extra["vanillaClasspath"] as FileCollection

dependencies {
    compileOnly(vanilla)
    runtimeOnly(vanilla)
}

application {
    mainClass.set("dev.magnetite.extractor.Extractor")
}

tasks.named<JavaExec>("run") {
    workingDir = rootProject.projectDir.resolve("../generated")
    args = listOf(rootProject.projectDir.resolve("../generated/extracted").absolutePath)
    jvmArgs("-Xmx4g")
}

// The vanilla jar references annotation classes that are not on the class path.
tasks.withType<JavaCompile>().configureEach {
    options.compilerArgs.add("-Xlint:-classfile")
}
