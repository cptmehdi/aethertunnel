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
        versionCode = 3
        versionName = "1.0.0"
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

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.getByName("debug")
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
}
