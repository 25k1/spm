-keep interface org.gozaltech.speakingmouse.tts.SpeechCallback { *; }
-keepclassmembers class * implements org.gozaltech.speakingmouse.tts.SpeechCallback {
    boolean audio(int);
    void mark(java.lang.String, long);
}
