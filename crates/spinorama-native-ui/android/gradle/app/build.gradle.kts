plugins {
    id("com.android.application")
}

val releaseSigning = listOf(
    "SPINORAMA_ANDROID_KEYSTORE",
    "SPINORAMA_ANDROID_STORE_PASSWORD",
    "SPINORAMA_ANDROID_KEY_ALIAS",
    "SPINORAMA_ANDROID_KEY_PASSWORD",
).associateWith { providers.environmentVariable(it).orNull }
val signRelease = releaseSigning.values.any { it != null }
if (signRelease) {
    val missing = releaseSigning.filterValues { it.isNullOrBlank() }.keys
    require(missing.isEmpty()) {
        "Set all Android release signing variables. Missing: ${missing.joinToString()}."
    }
}

android {
    namespace = "org.spinorama.app"
    compileSdk = 36

    defaultConfig {
        applicationId = "org.spinorama.app"
        minSdk = 26
        targetSdk = 36
        versionCode = 2
        versionName = "0.2.2"

        ndk {
            abiFilters += listOf("arm64-v8a")
        }

        manifestPlaceholders["nativeLibraryName"] = "spinorama_android"
    }

    if (signRelease) {
        signingConfigs.create("release") {
            storeFile = rootProject.file(releaseSigning.getValue("SPINORAMA_ANDROID_KEYSTORE")!!)
            storePassword = releaseSigning.getValue("SPINORAMA_ANDROID_STORE_PASSWORD")
            keyAlias = releaseSigning.getValue("SPINORAMA_ANDROID_KEY_ALIAS")
            keyPassword = releaseSigning.getValue("SPINORAMA_ANDROID_KEY_PASSWORD")
        }
    }

    buildTypes {
        debug {
            isDebuggable = true
            isJniDebuggable = true
        }
        release {
            isMinifyEnabled = false
            if (signRelease) {
                signingConfig = signingConfigs.getByName("release")
            }
        }
    }

    sourceSets {
        getByName("main") {
            jniLibs.srcDirs("src/main/jniLibs")
            // The dev.gpui.mobile platform glue is vendored under
            // src/main/java (from gpui-android in gpui-toolkit).
            java.srcDir("src/main/java")
        }
    }

    packaging {
        jniLibs {
            // Cargo also emits a cdylib for the solver linked into libspinorama_android.so.
            excludes += "**/libannotations_rust.so"
            keepDebugSymbols += listOf("*/arm64-v8a/libspinorama_android.so")
        }
    }
}

dependencies {
    testImplementation("junit:junit:4.13.2")
}
