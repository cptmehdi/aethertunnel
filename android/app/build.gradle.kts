plugins {
    id("com.android.application")
}

android {
    namespace = "com.aethertunnel.vpn"
    compileSdk = 34

    defaultConfig {
        applicationId = "com.aethertunnel.vpn"
        minSdk = 29
        targetSdk = 34
        versionCode = 12
        versionName = "2.0.5"
    }

    splits {
        abi {
            isEnable = true
            reset()
            include("arm64-v8a", "armeabi-v7a")
            isUniversalApk = false
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    signingConfigs {
        create("release") {
            // Debug key shared with v1.0.0 so v2.x installs as an in-place update.
            storeFile = rootProject.file("keystore/aether-debug.keystore")
            storePassword = "android"
            keyAlias = "androiddebugkey"
            keyPassword = "android"
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.getByName("release")
        }
    }

    lint {
        checkReleaseBuilds = false
        abortOnError = false
    }

    packaging {
        jniLibs {
            useLegacyPackaging = true
            keepDebugSymbols += listOf("**/libaether.so", "**/libaether_android.so", "**/libhev-socks5-tunnel.so")
        }
    }
}

dependencies {
    implementation(files("libs/hev-htproxy.jar"))
    implementation(files("libs/core.aar"))
}
