# Conduit is open source, so names stay readable. Crash reports and diagnostic
# logs need no mapping file, and names used by native code survive.
-dontobfuscate

# libmpv's libplayer.so finds these members by name, and the AAR ships no rules.
-keep class is.xyz.mpv.MPV {
    long nativeHandle;
    native <methods>;
    void eventProperty(...);
    void event(...);
    void logMessage(...);
}
-keep class is.xyz.mpv.MPVNode
-keep class is.xyz.mpv.MPVNode$* {
    <init>(...);
    *** INSTANCE;
    *** value;
}

# Rust calls the verifier over JNI and reads the result's fields (P2P builds only).
-keep,includedescriptorclasses class org.rustls.platformverifier.CertificateVerifier {
    *** verifyCertificateChain(...);
}
-keepclassmembers class org.rustls.platformverifier.VerificationResult {
    int code;
    java.lang.String message;
}
