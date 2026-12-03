// The Android library of outcome-hip4-uniffi: the generated Kotlin (src/main/kotlin) and the
// native libraries scripts/build-android.sh puts in src/main/jniLibs (arm64-v8a, x86_64).
//
//   ./gradlew testDebugUnitTest            vector tests on the JVM, against target/debug
//   ./gradlew connectedDebugAndroidTest    the same tests on a device or emulator
//   ./gradlew assembleRelease              build/outputs/aar/outcome-hip4-release.aar

import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.library") version "8.7.3"
    id("org.jetbrains.kotlin.android") version "2.0.21"
}

// The four vector files the tests read, from where the Rust tests read them. Only these:
// the parity folder also holds the generators and, after a regeneration, node_modules.
val vectorsDir = layout.buildDirectory.dir("generated/vectors")
val collectVectors by tasks.registering(Sync::class) {
    val parity = rootDir.resolve("../../trading/tests/parity")
    from(parity.resolve("trading-vectors.json"))
    from(parity.resolve("hip4/vectors")) {
        include("l1-actions.json", "user-signed.json", "price-format.json")
    }
    into(vectorsDir)
}

android {
    namespace = "xyz.outcome.hip4"
    compileSdk = 35
    ndkVersion = "29.0.14206865"

    defaultConfig {
        minSdk = 28
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        // JNA's AAR also ships 32-bit libraries; the core is built for these two only.
        ndk.abiFilters += listOf("arm64-v8a", "x86_64")
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    sourceSets {
        getByName("test").kotlin.srcDir("src/sharedTest/kotlin")
        getByName("androidTest") {
            kotlin.srcDir("src/sharedTest/kotlin")
            assets.srcDir(vectorsDir)
        }
    }

    testOptions {
        unitTests.all { test ->
            // The host library from `cargo build -p outcome-hip4-uniffi` (scripts/build-android.sh).
            test.systemProperty("jna.library.path", "$rootDir/../../target/debug")
            test.systemProperty("vectors.dir", vectorsDir.get().asFile.path)
            test.dependsOn(collectVectors)
        }
    }
}

kotlin {
    compilerOptions {
        jvmTarget.set(JvmTarget.JVM_17)
    }
}

// The androidTest APK packs the vectors as assets, so its asset merge needs them first.
tasks.matching { it.name.matches(Regex("merge.*AndroidTestAssets")) || it.name.startsWith("connected") }
    .configureEach { dependsOn(collectVectors) }

dependencies {
    implementation("net.java.dev.jna:jna:5.19.1@aar")

    testImplementation("net.java.dev.jna:jna:5.19.1")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20240303")

    androidTestImplementation("androidx.test.ext:junit:1.2.1")
    androidTestImplementation("androidx.test:runner:1.6.2")
}

// The same inputs give the same AAR (and release checksum).
tasks.withType<AbstractArchiveTask>().configureEach {
    isPreserveFileTimestamps = false
    isReproducibleFileOrder = true
}
