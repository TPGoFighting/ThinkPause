# ThinkPause

ThinkPause 是一款 Android 手写反思日记：用户在纸面上书写，停笔后可选择把当前页交给兼容 OpenAI Chat Completions 的视觉模型，获得一段以手写形式呈现的简短回信。

## 架构

- `riddle-core/`：Rust 核心，负责笔迹、状态机、视觉模型流式回信和 JNI 桥接。
- `android/`：Java `SurfaceView` Android 应用；包含本地日记、设置、隐私同意和云端配置。
- `demo-host/`：Rust 桌面演示宿主。

云端功能默认关闭。Base URL、API Key 和模型名称仅在应用设置中配置；API Key 使用 Android Keystore 加密保存，绝不应写入源码或提交到仓库。

## Android 调试构建

准备 Android SDK、NDK、Java 21 和 `cargo-ndk` 后：

```bash
cd riddle-core
ANDROID_NDK_HOME=/path/to/android-ndk \
  cargo ndk --target aarch64-linux-android --platform 24 -- build --features android-jni

cp target/aarch64-linux-android/debug/libriddle_core.so \
  ../android/app/src/main/jniLibs/arm64-v8a/libriddle_core.so

cd ../android
./gradlew :app:testDebugUnitTest :app:assembleDebug
```

调试 APK 位于 `android/app/build/outputs/apk/debug/app-debug.apk`，该产物不会提交到 Git。

## 隐私

手写内容默认仅在本机处理。启用云端神谕前，应用会要求用户明确同意上传当前页图片；关闭云端后不会发起模型请求。
