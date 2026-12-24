plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}
android {
    namespace = "com.koldchan.koldify"
    compileSdk = 35
    defaultConfig {
        applicationId = "com.koldchan.koldify"
        minSdk = 26
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.8-android-preview"
    }
}
