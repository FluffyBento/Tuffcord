plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "io.github.fluffybento.tuffcord"
    compileSdk = 35

    defaultConfig {
        applicationId = "io.github.fluffybento.tuffcord"
        minSdk = 26
        targetSdk = 35
        versionCode = 180
        versionName = "1.8.0"
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            // Sign release builds with debug key when no release keystore is configured
            signingConfig = signingConfigs.getByName("debug")
        }
        debug {
            isMinifyEnabled = false
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions {
        jvmTarget = "17"
    }

    sourceSets {
        getByName("main") {
            jniLibs.srcDirs("src/main/jniLibs")
        }
    }

    packaging {
        jniLibs {
            useLegacyPackaging = true
        }
    }
}
