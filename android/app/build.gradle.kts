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

    defaultConfig {
        applicationId = "com.canon.mobileprint.flutter"
        minSdk = 24
        targetSdk = 34
        versionCode = flutter.versionCode
        versionName = flutter.versionName
        ndk {
            abiFilters += listOf("arm64-v8a", "armeabi-v7a")
        }
    }

    signingConfigs {
        val storePath = keyProps.getProperty("storeFile")
        val alias = keyProps.getProperty("keyAlias")
        val pass = keyProps.getProperty("storePassword")
        if (!storePath.isNullOrBlank() && !alias.isNullOrBlank() && !pass.isNullOrBlank()) {
            create("release") {
                storeFile = file(storePath)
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
