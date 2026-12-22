// Kotlin 2.3 needs R8 8.13.19 or newer. Drop this once AGP bundles it (8.13.2+).
buildscript {
    repositories { google() }
    dependencies { classpath("com.android.tools:r8:8.13.25") }
}

plugins {
    kotlin("multiplatform") version "2.3.0" apply false
    kotlin("plugin.serialization") version "2.3.0" apply false
    id("org.jetbrains.compose") version "1.10.0" apply false
    id("org.jetbrains.kotlin.plugin.compose") version "2.3.0" apply false
    id("com.android.application") version "8.10.1" apply false
    id("app.cash.sqldelight") version "2.3.2" apply false
}
