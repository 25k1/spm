plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

val repository = rootDir.parentFile
val engineVersion = Regex("""(?m)^version = "([^"]+)"""").find(repository.resolve("Cargo.toml").readText())?.groupValues?.get(1) ?: error("no version in Cargo.toml")
val releaseKeystore = providers.environmentVariable("SPM_KEYSTORE")

android {
    namespace = "org.gozaltech.speakingmouse.tts"
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }

    defaultConfig {
        applicationId = "org.gozaltech.speakingmouse.tts"
        minSdk = 26
        targetSdk = 37
        versionCode = 1
        versionName = engineVersion
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk {
            abiFilters += setOf("arm64-v8a", "armeabi-v7a", "x86_64")
        }
    }

    signingConfigs {
        if (releaseKeystore.isPresent) {
            create("release") {
                storeFile = file(releaseKeystore.get())
                storePassword = providers.environmentVariable("SPM_KEYSTORE_PASSWORD").get()
                keyAlias = providers.environmentVariable("SPM_KEY_ALIAS").get()
                keyPassword = providers.environmentVariable("SPM_KEY_PASSWORD").get()
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = signingConfigs.findByName("release") ?: signingConfigs.getByName("debug")
        }
    }

    sourceSets {
        getByName("main") {
            jniLibs.directories.add(repository.resolve("target/android/jniLibs").path)
            assets.directories.add(repository.resolve("data").path)
        }
        getByName("androidTest") {
            assets.directories.add(repository.resolve("tests/corpus").path)
            assets.directories.add(repository.resolve("tests/golden").path)
        }
    }

    packaging {
        jniLibs.keepDebugSymbols.add("**/libspmandroid.so")
        resources.excludes += setOf("kotlin/**", "META-INF/*.version", "META-INF/**/*.kotlin_module", "DebugProbesKt.bin")
    }

    buildFeatures {
        compose = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    lint {
        abortOnError = true
        warningsAsErrors = true
        disable += setOf("GradleDependency", "AndroidGradlePluginVersion", "NewerVersionAvailable", "OldTargetApi")
    }

    testOptions {
        unitTests.all {
            it.systemProperty("java.library.path", repository.resolve("target/release").path)
            it.systemProperty("spm.root", repository.path)
        }
    }
}

kotlin {
    compilerOptions {
        allWarningsAsErrors = true
    }
}

dependencies {
    val compose = platform("androidx.compose:compose-bom:2026.12.00")
    implementation(compose)
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.13.0")
    implementation("androidx.core:core-ktx:1.19.1")
    androidTestImplementation(compose)
    androidTestImplementation("androidx.compose.ui:ui-test-junit4")
    debugImplementation("androidx.compose.ui:ui-test-manifest")
    testImplementation("junit:junit:4.13.2")
    androidTestImplementation("androidx.test:runner:1.7.0")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
}
