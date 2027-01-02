# kotlinx.serialization runtime & generated serializers
-keepattributes *Annotation*, InnerClasses
-dontnote kotlinx.serialization.AnnotationsKt
-keepclassmembers class kotlinx.serialization.json.** {
    *** Companion;
}
-keepclasseswithmembers class kotlinx.serialization.json.** {
    kotlinx.serialization.KSerializer serializer(...);
}
-keep,includedescriptorclasses class dev.arcpi.kit.**$$serializer { *; }
-keepclassmembers class dev.arcpi.kit.** {
    *** Companion;
}
-keepclasseswithmembers class dev.arcpi.kit.** {
    kotlinx.serialization.KSerializer serializer(...);
}
-keep @kotlinx.serialization.Serializable class dev.arcpi.kit.** { *; }

# Keep BouncyCastle crypto primitives used by Noise handshake
-keep class org.bouncycastle.** { *; }
-dontwarn org.bouncycastle.**
