plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "app.amber.car"
    compileSdk = 35

    defaultConfig {
        applicationId = "app.amber.car"
        minSdk = 26
        // Kept at Android 10 (API 29) on purpose: with requestLegacyExternalStorage="true" the
        // app gets the legacy storage model on Android 11 TV / projector firmware that has NO
        // "All files access" toggle and NO system file picker. With targetSdk 30+ those devices
        // enforce scoped storage, under which USB volumes are completely invisible to third-party
        // apps (0 files from a folder that clearly has thousands of songs / the .lic file).
        targetSdk = 29
        versionCode = 47
        versionName = "0.4.32"
    }

    signingConfigs {
        create("release") {
            // Fixed signing key committed to the repo (not a secret: only used for sideloaded
            // builds). Local builds and GitHub Actions must sign with the same key, otherwise
            // Android refuses to install an update over the previous version and users have to
            // uninstall first, which wipes saved settings and the activation key.
            storeFile = file("amber-release.jks")
            storePassword = "android"
            keyAlias = "androiddebugkey"
            keyPassword = "android"
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.getByName("release")
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions {
        jvmTarget = "17"
    }
    buildFeatures {
        compose = true
    }
    packaging {
        resources {
            excludes += "/META-INF/{AL2.0,LGPL2.1}"
        }
    }
    lint {
        // targetSdk is pinned to 29 on purpose (legacy storage for Android 11 TV / projector
        // firmware without an "All files access" toggle); the app is sideloaded, not on Play.
        disable += "ExpiredTargetSdkVersion"
    }
}

dependencies {
    val composeBom = platform("androidx.compose:compose-bom:2024.10.01")
    implementation(composeBom)
    implementation("androidx.core:core-ktx:1.15.0")
    implementation("androidx.activity:activity-compose:1.9.3")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.8.7")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.8.7")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.ui:ui-graphics")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-core")
    implementation("androidx.media3:media3-exoplayer:1.5.1")
    implementation("androidx.media3:media3-session:1.5.1")

    testImplementation("junit:junit:4.13.2")
    // Real org.json for unit tests (the android.jar stub throws on every call).
    testImplementation("org.json:json:20231013")
    debugImplementation("androidx.compose.ui:ui-tooling")
}
