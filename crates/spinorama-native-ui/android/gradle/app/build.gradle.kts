plugins {
    id("com.android.application")
}

android {
    namespace = "org.spinorama.app"
    compileSdk = 35

    defaultConfig {
        applicationId = "org.spinorama.app"
        minSdk = 26
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.0"

        ndk {
            abiFilters += listOf("arm64-v8a")
        }

        manifestPlaceholders["nativeLibraryName"] = "spinorama_android"
    }

    buildTypes {
        debug {
            isDebuggable = true
            isJniDebuggable = true
        }
        release {
            isMinifyEnabled = false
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
            keepDebugSymbols += listOf("*/arm64-v8a/libspinorama_android.so")
        }
    }
}

dependencies {
    testImplementation("junit:junit:4.13.2")
}
