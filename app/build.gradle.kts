
plugins {
    id("com.android.application") version "8.7.3"
    id("org.jetbrains.kotlin.android") version "2.0.21"
}

android {
    namespace = "com.koldchan.koldify"
    compileSdk = 35

    defaultConfig {
        applicationId = "com.koldchan.koldify"
        minSdk = 26
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.8"
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }
}
