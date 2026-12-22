import java.util.Properties

plugins {
  alias(libs.plugins.android.application)
  alias(libs.plugins.compose.compiler)
  alias(libs.plugins.kotlin.serialization)
}

android {
  namespace = "com.formatune.app"
  compileSdk = 36

  val overrideVersionCode = (findProperty("versionCode") as? String)?.toIntOrNull()
  val overrideVersionName = (findProperty("versionName") as? String)?.takeIf { it.isNotBlank() }
  val isBetaRelease =
    (findProperty("isBeta") as? String)?.toBoolean() == true ||
      (overrideVersionName?.contains('-') == true)

  defaultConfig {
    applicationId = if (isBetaRelease) "com.formatune.app.beta" else "com.formatune.app"
    manifestPlaceholders["appLabel"] = if (isBetaRelease) "Formatune Beta" else "Formatune"
    minSdk = 26
    targetSdk = 36
    versionCode = overrideVersionCode ?: 3
    versionName = overrideVersionName ?: "0.2.0"
  }

  val keystorePropsFile = rootProject.file("keystore.properties")
  val keystoreProps = Properties().apply {
    if (keystorePropsFile.isFile) {
      keystorePropsFile.inputStream().use { load(it) }
    }
  }
  val envKeystorePath = System.getenv("ANDROID_KEYSTORE_PATH")?.takeIf { it.isNotBlank() }
  val propStoreFile = keystoreProps.getProperty("storeFile")?.takeIf { it.isNotBlank() }
  val releaseStoreFile = when {
    envKeystorePath != null -> file(envKeystorePath)
    propStoreFile != null -> rootProject.file(propStoreFile)
    else -> null
  }
  val releaseStorePassword =
    System.getenv("ANDROID_KEYSTORE_PASSWORD")?.takeIf { it.isNotBlank() }
      ?: keystoreProps.getProperty("storePassword")?.takeIf { it.isNotBlank() }
  val releaseKeyAlias =
    System.getenv("ANDROID_KEY_ALIAS")?.takeIf { it.isNotBlank() }
      ?: keystoreProps.getProperty("keyAlias")?.takeIf { it.isNotBlank() }
  val releaseKeyPassword =
    System.getenv("ANDROID_KEY_PASSWORD")?.takeIf { it.isNotBlank() }
      ?: keystoreProps.getProperty("keyPassword")?.takeIf { it.isNotBlank() }
  val hasReleaseSigning =
    releaseStoreFile != null &&
      releaseStoreFile.isFile &&
      releaseStorePassword != null &&
      releaseKeyAlias != null &&
      releaseKeyPassword != null

  signingConfigs {
    if (hasReleaseSigning) {
      create("release") {
        storeFile = releaseStoreFile
        storePassword = releaseStorePassword
        keyAlias = releaseKeyAlias
        keyPassword = releaseKeyPassword
      }
    }
  }

  buildTypes {
    debug {
      applicationIdSuffix = ".debug"
      manifestPlaceholders["appLabel"] = "Formatune Debug"
    }
    release {
      isMinifyEnabled = false
      signingConfig =
        if (hasReleaseSigning) {
          signingConfigs.getByName("release")
        } else {
          signingConfigs.getByName("debug")
        }
      proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
    }
  }

  val enableAbiSplits = (findProperty("enableAbiSplits") as? String)?.toBoolean() == true
  if (enableAbiSplits) {
    splits {
      abi {
        isEnable = true
        reset()
        include("arm64-v8a", "x86_64")
        isUniversalApk = true
      }
    }
  }
  compileOptions {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
  }
  buildFeatures {
    compose = true
    aidl = false
    buildConfig = false
    shaders = false
  }

  packaging {
    resources {
      excludes += "/META-INF/{AL2.0,LGPL2.1}"
    }
  }
}

kotlin {
  jvmToolchain(17)
}

dependencies {
  val composeBom = platform(libs.androidx.compose.bom)
  implementation(composeBom)
  androidTestImplementation(composeBom)

  // Core Android dependencies
  implementation(libs.androidx.core.ktx)
  implementation(libs.androidx.lifecycle.runtime.ktx)
  implementation(libs.androidx.activity.compose)

  // Arch Components
  implementation(libs.androidx.lifecycle.runtime.compose)
  implementation(libs.androidx.lifecycle.viewmodel.compose)

  // Compose
  implementation(libs.androidx.compose.ui)
  implementation(libs.androidx.compose.ui.tooling.preview)
  implementation(libs.androidx.compose.material3)
  implementation(libs.androidx.compose.material.icons.extended)
  implementation(libs.androidx.documentfile)
  implementation(libs.kotlinx.serialization.json)
  // Tooling
  debugImplementation(libs.androidx.compose.ui.tooling)
  // Instrumented tests
  androidTestImplementation(libs.androidx.compose.ui.test.junit4)
  debugImplementation(libs.androidx.compose.ui.test.manifest)

  // Local tests: jUnit, coroutines, Android runner
  testImplementation(libs.junit)
  testImplementation(libs.kotlinx.coroutines.test)

  // Instrumented tests: jUnit rules and runners
  androidTestImplementation(libs.androidx.test.core)
  androidTestImplementation(libs.androidx.test.ext.junit)
  androidTestImplementation(libs.androidx.test.runner)
  androidTestImplementation(libs.androidx.test.espresso.core)

  // Navigation
  implementation(libs.androidx.navigation3.ui)
  implementation(libs.androidx.navigation3.runtime)
  implementation(libs.androidx.lifecycle.viewmodel.navigation3)
}
