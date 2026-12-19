plugins {
    id("com.android.application")
}

android {
    namespace = "uk.home.pulsefire"
    compileSdk = 34
    // Native libraries (libpulsefire.so) are built by cargo-ndk into
    // src/main/jniLibs/arm64-v8a before Gradle runs; see .github/workflows/android.yml.
    ndkVersion = System.getenv("ANDROID_NDK_VERSION") ?: "27.2.12479018"

    defaultConfig {
        applicationId = "uk.home.pulsefire"
        minSdk = 32
        // Meta takes new immersive apps at exactly 34.
        targetSdk = 34
        versionCode = (System.getenv("PULSEFIRE_VERSION_CODE") ?: "1").toInt()
        versionName = "0.1.0"
        // The Quest is arm64; the emulator job in CI builds x86_64 instead.
        ndk { abiFilters += listOf(System.getenv("PULSEFIRE_ABI") ?: "arm64-v8a") }
    }

    // CI passes one persistent key so a new APK installs over the last one
    // (each runner's own debug key differs). Local builds use ~/.android.
    System.getenv("PULSEFIRE_KEYSTORE")?.let { path ->
        signingConfigs.getByName("debug") {
            storeFile = file(path)
            storePassword = "android"
            keyAlias = "androiddebugkey"
            keyPassword = "android"
        }
    }

    buildTypes {
        getByName("debug") {
            isDebuggable = true
            isJniDebuggable = false
        }
        // What a player would get: not debuggable. Signed with the same key
        // until there is a store key, so it installs over the debug build.
        getByName("release") {
            isMinifyEnabled = false
            signingConfig = signingConfigs.getByName("debug")
        }
    }

    packaging {
        jniLibs {
            // Keep .so files uncompressed and page-aligned for fast loading.
            useLegacyPackaging = false
            keepDebugSymbols += "**/libpulsefire.so"
        }
    }
}

dependencies {
    // Khronos standard OpenXR loader for Android (runtime-broker discovery).
    implementation("org.khronos.openxr:openxr_loader_for_android:1.1.65")
}
