# The Rust core resolves these native methods by their JNI symbol names.
-keepclasseswithmembernames class com.riddle.diary.DiaryView {
    native <methods>;
}

# Activities are entered from the manifest and should retain their public names.
-keep class com.riddle.diary.DiaryActivity { *; }
-keep class com.riddle.diary.SettingsActivity { *; }
-keep class com.riddle.diary.JournalActivity { *; }
