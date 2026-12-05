import java.util.Properties
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("rust")
}

val tauriProperties = Properties().apply {
    val propFile = file("tauri.properties")
    if (propFile.exists()) {
        propFile.inputStream().use { load(it) }
    }
}

// Release signing (security review SH-11; preview releases D-366). The
// keystore stays outside the repository: its path, password and key alias
// come from these environment variables, set only on the computer that
// signs. When any is missing the release build is left unsigned, as it
// always was (CI and contributors). Never put a key or password in the
// repository or in GitHub secrets; docs/PREVIEW-RELEASE.md has the steps.
val releaseKeystore: String? = System.getenv("HW_ANDROID_KEYSTORE")?.takeIf { it.isNotBlank() }
val releaseKeystorePassword: String? = System.getenv("HW_ANDROID_KEYSTORE_PASSWORD")?.takeIf { it.isNotEmpty() }
val releaseKeyAlias: String? = System.getenv("HW_ANDROID_KEY_ALIAS")?.takeIf { it.isNotBlank() }
val signRelease = releaseKeystore != null && releaseKeystorePassword != null && releaseKeyAlias != null
// Some but not all set (a missing password file, a typo) would quietly give
// an unsigned package: stop instead (review of PR #54).
if (!signRelease && (releaseKeystore != null || releaseKeystorePassword != null || releaseKeyAlias != null)) {
    throw GradleException(
        "Release signing needs all of HW_ANDROID_KEYSTORE, HW_ANDROID_KEYSTORE_PASSWORD and HW_ANDROID_KEY_ALIAS, or none of them"
    )
}

android {
    compileSdk = 36
    namespace = "app.housewright"
    defaultConfig {
        manifestPlaceholders["usesCleartextTraffic"] = "false"
        applicationId = "app.housewright"
        minSdk = 26
        targetSdk = 36
        versionCode = tauriProperties.getProperty("tauri.android.versionCode", "1").toInt()
        versionName = tauriProperties.getProperty("tauri.android.versionName", "1.0")
    }
    signingConfigs {
        if (signRelease) {
            create("release") {
                storeFile = file(releaseKeystore!!)
                storePassword = releaseKeystorePassword
                keyAlias = releaseKeyAlias
                // A PKCS12 keystore has one password for the store and the
                // key; HW_ANDROID_KEY_PASSWORD only if yours differs.
                keyPassword = System.getenv("HW_ANDROID_KEY_PASSWORD")?.takeIf { it.isNotEmpty() } ?: releaseKeystorePassword
            }
        }
    }
    buildTypes {
        getByName("debug") {
            manifestPlaceholders["usesCleartextTraffic"] = "true"
            isDebuggable = true
            isJniDebuggable = true
            isMinifyEnabled = false
            packaging {
                jniLibs.keepDebugSymbols.add("*/arm64-v8a/*.so")
                jniLibs.keepDebugSymbols.add("*/armeabi-v7a/*.so")
                jniLibs.keepDebugSymbols.add("*/x86/*.so")
                jniLibs.keepDebugSymbols.add("*/x86_64/*.so")
            }
        }
        getByName("release") {
            // Never debuggable (SH-12); signed only when the variables are set.
            isDebuggable = false
            if (signRelease) {
                signingConfig = signingConfigs.getByName("release")
            }
            optimization {
               enable = true
            }
            proguardFiles(
                *fileTree(".") {
                  include("**/*.pro")
                  exclude("build/**")
                }.files.toTypedArray()
            )
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }
    buildFeatures {
        buildConfig = true
    }
}

kotlin {
    compilerOptions {
        jvmTarget = JvmTarget.JVM_1_8
    }
}

rust {
    rootDirRel = "../../../"
}

dependencies {
    implementation("androidx.webkit:webkit:1.14.0")
    implementation("androidx.appcompat:appcompat:1.8.0")
    implementation("androidx.activity:activity-ktx:1.10.1")
    implementation("com.google.android.material:material:1.14.0")
    implementation("androidx.lifecycle:lifecycle-process:2.10.0")
    testImplementation("junit:junit:4.13.2")
    androidTestImplementation("androidx.test.ext:junit:1.1.4")
    androidTestImplementation("androidx.test.espresso:espresso-core:3.5.0")
}

apply(from = file("tauri.build.gradle.kts"))
