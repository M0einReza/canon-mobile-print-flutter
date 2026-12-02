import java.util.Properties

plugins {
    id("com.android.application")
    id("dev.flutter.flutter-gradle-plugin")
}

val keyPropsFile = rootProject.file("key.properties")
val keyProps = Properties().apply {
    if (keyPropsFile.isFile) {
        keyPropsFile.inputStream().use { load(it) }
    }
}

android {
    namespace = "com.canon.mobileprint.flutter"
    compileSdk = 34
    ndkVersion = "26.1.10909125"

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    buildFeatures {
        resValues = true
    }

    defaultConfig {
        applicationId = "com.canon.mobileprint.flutter"
        minSdk = 24
        targetSdk = 34
        versionCode = flutter.versionCode
        versionName = flutter.versionName
        // Overridden per flavor below; the default keeps the historical label.
        manifestPlaceholders["appLabel"] = "Canon Mobile Print"
        ndk {
            abiFilters += listOf("arm64-v8a", "armeabi-v7a")
        }
    }

    flavorDimensions += "variant"

    productFlavors {
        // Production identity — installs over the existing release build.
        create("production") {
            dimension = "variant"
            applicationId = "com.canon.mobileprint.flutter"
            manifestPlaceholders["appLabel"] = "Canon Mobile Print"
            resValue("string", "print_service_vendor", "Canon")
        }
        // Sibling install for A/B comparison: distinct id, label and icon.
        create("dev") {
            dimension = "variant"
            applicationId = "com.canon.mobileprint.flutter.dev"
            manifestPlaceholders["appLabel"] = "Canon Print DEV"
            resValue("string", "print_service_vendor", "Canon DEV")
            versionNameSuffix = "-dev"
        }
    }

    signingConfigs {
        val storePath = keyProps.getProperty("storeFile")
        val alias = keyProps.getProperty("keyAlias")
        val pass = keyProps.getProperty("storePassword")
                if (!storePath.isNullOrBlank() && !alias.isNullOrBlank() && !pass.isNullOrBlank()) {
            create("release") {
                storeFile = rootProject.file(storePath)
                keyAlias = alias
                storePassword = pass
                keyPassword = keyProps.getProperty("keyPassword") ?: pass
            }
        }
    }

    buildTypes {
        release {
            val releaseCfg = signingConfigs.findByName("release")
            signingConfig = releaseCfg ?: signingConfigs.getByName("debug")
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
        }
    }

    packaging {
        jniLibs {
            useLegacyPackaging = false
            // libcanon_core.so is only built for arm64-v8a and armeabi-v7a.
            // Without these excludes, Gradle still bundles Flutter's x86_64
            // engine; the app installs on an emulator and then crashes in
            // System.loadLibrary("canon_core") on first print.
            excludes += "lib/x86_64/**"
        }
    }
}

kotlin {
    compilerOptions {
        jvmTarget = org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17
    }
}

flutter {
    source = "../.."
}
