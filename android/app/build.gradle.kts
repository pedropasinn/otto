plugins {
    id("com.android.application")
}

android {
    namespace = "dev.pedropasin.otto"
    compileSdk = 36

    defaultConfig {
        applicationId = "dev.pedropasin.otto"
        minSdk = 33
        targetSdk = 36
        versionCode = 1
        versionName = "0.1"
    }

    buildTypes {
        release {
            // O app é uma casca pequena: sem ofuscação, para o que roda ser o que está escrito.
            isMinifyEnabled = false
            // Assinada com a chave de depuração local, como os outros apps do usuário.
            signingConfig = signingConfigs.getByName("debug")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    lint {
        abortOnError = true
        disable += setOf("SetTextI18n", "HardcodedText", "GradleDependency", "NewerVersionAvailable", "OldTargetApi", "AndroidGradlePluginVersion")
    }
}

dependencies {
    // Só para ler o QR do endereço na primeira configuração.
    implementation("com.google.zxing:core:3.5.3")
    testImplementation("junit:junit:4.13.2")
}
