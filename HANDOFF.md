# ThinkPause 交接文档

> 更新时间：2026-07-16（Asia/Shanghai）
> 项目根目录：`/Users/tylertang/Developer/ai-coding/MagicPad`
> GitHub：<https://github.com/TPGoFighting/ThinkPause>

## 一句话状态

ThinkPause 的 Android 原生 Demo 已端到端跑通：用户手写当前页，停笔后在用户明确开启云端功能的前提下上传图片到兼容 OpenAI Chat Completions 的视觉模型，模型回复以手写墨迹呈现、随后淡去；本地日记和 API Key 均加密保存。

Flutter Android 迁移已进入实现：本地书写控制器、纯 Flutter `Listener + CustomPainter`
画布、Rust C ABI 的 Dart FFI 绑定与显式同意门控的 Oracle 会话协调器均已建立。
真实画布 PNG 导出、本地 Oracle 写作页 composition、可观察授权边界与 FFI 回复笔画批读取
已完成；真实访问仓库、回复安全区域规划、代理、设置和日记库仍待后续小步完成。

## 已完成工作

### 产品与 Android 功能

- 产品名称确定为 **ThinkPause（TP）**，并围绕暖纸、墨黑、棕色神谕色完成中文优先的 UI 设计落地。
- 已实现写作页、平板侧栏、设置页、隐私同意页、本地日记库和本地保存。
- 写作页已具备：书写、压感、历史触控采样、撤销、橡皮、清空、保存和云端状态提示。
- 云端配置 UI 已包含用户要求的三个字段：**Base URL、API Key、模型**。
- 云端功能默认关闭；用户需确认隐私提示后才能启用。更换 Base URL、API Key 或模型会撤销云端同意。
- API Key 通过 Android Keystore 的 AES-GCM 加密保存；日记内容存于加密的 no-backup 目录。
- 模型回信具备流式处理、超时保护、回复区域自动换行和底部安全边界，避免回复笔画被页面截断。
- 手写输入已使用 Android 历史采样和非缓冲分发，降低“跟手”卡顿；当前仍需要在真实平板继续性能验证。

### Rust 核心

- `riddle-core` 是 `cdylib + rlib`，实现笔迹、擦除、状态机、截图、视觉模型请求、SSE 解析和手写回复规划。
- 视觉模型使用兼容 OpenAI Chat Completions 的 HTTP/SSE 请求，支持可配置 Base URL 与模型。
- Rust 单元测试覆盖流解析、编码、回复安全区域等关键逻辑。

### Flutter 迁移（2026-07-16）

- `flutter/` 已建立 Flutter 应用壳和暖纸/墨黑主题；`WritingCanvas` 用原始指针事件与
  `CustomPainter` 处理压感、单指锁定、橡皮、撤销、清空和归档状态。
- `WritingDocumentController` 用 revision 与 turn ID 隔离异步回合；停笔两秒只产生本地
  自动回合意图，不直接上传内容。
- `OracleSessionController` 在明确同意前不会导出 PNG、配置或提交 FFI；新笔迹或页面释放会
  取消活动 native turn，旧事件不会影响新 revision。
- `CanvasPageSubmissionExporter` 只捕获用户墨迹层，回复/预览和页面控件不进入 PNG；它不写
  文件，且在 `toImage` 前限制物理像素比、边长和总像素预算。
- `OracleWritingSession` 与 `OracleWritingPage` 让页面、exporter 和会话控制器共享唯一画布
  boundary；页面只接收调用方提供的 fake/未来 FFI core 与显式同意访问仓库。活动回合采用
  单飞本地轮询，卸载会停止轮询、取消回合并释放 core。
- `ThinkPauseApp` 仍只渲染本地 `WritingPage`，不保存或构造服务配置、令牌、真实 API Key，
  因此当前 Flutter app 不会触发上传。
- `OracleAccessRepository.changes` 让同一仓库实例的授权/配置替换即时失效会话；流 error/close
  会持续拒绝新提交，直到可信 replacement snapshot 到达。该流不包含 API Key、PNG 或笔迹数据。
- Flutter 全量测试 50 项通过，行覆盖率 88.35%；详情见
  [Flutter 控制器 TDD](docs/testing/flutter-writing-document-controller.tdd.md) 与
  [Oracle 会话 TDD](docs/testing/flutter-oracle-session-controller.tdd.md) 和
  [画布 PNG 导出器 TDD](docs/testing/flutter-canvas-page-submission-exporter.tdd.md) 与
  [Oracle 写作页装配 TDD](docs/testing/flutter-oracle-writing-composition.tdd.md) 与
  [可观察授权 TDD](docs/testing/flutter-observable-oracle-access.tdd.md)。
- Rust ABI v2 现已以可选 capability 提供回复笔画批读取：worker 的 `Event::Ink` 在 Rust 内
  转为有界 `READY` 笔画批，不再跨 FFI 暴露模型回复明文；Flutter 绑定读取后归入既有
  `replyStrokes` 事件。详情见
  [Phase 5A FFI 批读取](docs/migration/phase-5-reply-stroke-batch-transport.md)。当前居中
  规划尚未接收用户笔迹安全边界，不应把它误报为完整真机手写回信体验。
- 授权访问仓库目前是拉取式：页面在父级替换仓库时会调用 `invalidateAccess()` 取消活动回合
  并保留用户笔迹；同一仓库实例的撤回会在下一次轮询前按版本失效。设置页仍应新增撤回通知，
  以避免等待一个轮询周期。

### Android 构建、测试与产物

- Android 单元测试目录：`android/app/src/test/java/com/riddle/diary/`。
- Rust 单元测试位于各 `riddle-core/src/*.rs` 文件中。
- Debug APK、未签名 Release APK/AAB 均可由下方构建命令重新生成。
- 为释放空间，2026-07-14 已清理 `android/app/build/`、Gradle 缓存和 Rust `target/` 缓存；因此当前工作区不保留 APK/AAB 成品。
- Release 签名仍未完成；重新生成的 AAB 在配置正式签名前不能提交 Google Play。
- 当前仅打包 `arm64-v8a` 原生库。

### 仓库与文档

- 公共 GitHub 仓库已创建并推送：<https://github.com/TPGoFighting/ThinkPause>
- 当前开发分支：`codex/flutter-migration-checkpoint`（草稿 PR #1）
- 已推送 Flutter 迁移基础提交：`45ccecd feat: document Flutter migration foundation`
- 已新增 Flutter 架构决策文档：[FLUTTER_MIGRATION_PLAN.md](FLUTTER_MIGRATION_PLAN.md)。

## 当前技术架构

```mermaid
flowchart LR
  A["Java Activity / 设置 / 日记库"] --> B["DiaryView / SurfaceView"]
  B -->|"MotionEvent、压感、历史采样"| C["Android JNI 裸桥接"]
  C --> D["Rust riddle-core"]
  D --> E["状态机 / PNG / 手写合成"]
  E --> F["视觉模型 API / SSE"]
  F --> D
  D -->|"完整 ARGB 像素帧"| C
  C --> B
  A --> G["Android Keystore + AES-GCM"]
```

### 关键文件

| 领域 | 文件 |
|---|---|
| Android 写作页与边到边/平板布局 | `android/app/src/main/java/com/riddle/diary/DiaryActivity.java` |
| 手写输入、JNI 调用、像素帧绘制 | `android/app/src/main/java/com/riddle/diary/DiaryView.java` |
| 云端设置、隐私与日记设置 | `android/app/src/main/java/com/riddle/diary/SettingsActivity.java` |
| API Key 加密设置 | `android/app/src/main/java/com/riddle/diary/AppSettings.java` |
| 加密本地日记 | `android/app/src/main/java/com/riddle/diary/JournalRepository.java` |
| JNI 桥接 | `riddle-core/src/jni.rs` |
| 手写状态机与回复边界 | `riddle-core/src/diary.rs` |
| 模型协议、视觉上传与 SSE | `riddle-core/src/oracle.rs` |
| Flutter 迁移决策 | `FLUTTER_MIGRATION_PLAN.md` |
| Flutter 本地页面装配检查点 | `docs/migration/phase-3-oracle-writing-composition-checkpoint.md` |
| 可观察授权边界检查点 | `docs/migration/phase-4-observable-oracle-access-checkpoint.md` |

## 已知问题与技术债

### 高优先级

1. **JNI 是 Android 专属**：当前手写 JNI vtable 无法复用到 iOS、macOS 或 Windows。
2. **全量帧传输成本高**：Rust 每帧输出 1620×2160 ARGB 像素，跨 JNI 到 Java `Bitmap` 后再绘制，是跨平台和性能上的最大结构性问题。
3. **核心配置依赖全局环境变量**：`riddle-core/src/jni.rs` 会以 `std::env` 写入 Base URL、API Key、模型等配置；应改为显式配置对象，避免进程级状态。
4. **画布与文件路径耦合 Android**：核心中存在固定画布尺寸以及 Android 专属 PNG 路径，应改为逻辑坐标和宿主传入的 PNG 字节/路径。
5. **仅单 ABI**：现阶段只有 `arm64-v8a`；正式 Play 发布至少应规划 `armeabi-v7a` 与 `x86_64`，或明确采用 ABI 策略与 App Bundle。

### 中优先级

1. 云端设置在已有页面打开后需要通过“新建页/重建页面”应用到 Rust 核心，后续应做明确的热重载或状态提示。
2. 手写低延迟已在模拟器验证，但必须在真实 Android 平板和手写笔上用 Perfetto/帧时序验证。
3. Release 产物尚未配置正式签名；AAB 目前未签名，不能提交 Google Play。
4. 需要补齐 Android 仪器化测试/E2E 测试，覆盖隐私同意、密钥替换、云端失败、保存/清除和手写主链路。
5. 如已有外部测试用户，Flutter 版本需要评估 Android 加密日记数据迁移；若仍是内部 Demo，可在首版 Flutter 中不迁移历史数据。

## 即将执行的工作

### 建议下一主线：Flutter Android 迁移（先不做 Web）

#### 下一小步：回复安全区域规格与动态库集成（先不接真实网络）

1. 抽出不依赖 `diary.rs` 固定屏幕尺寸的纯 Rust 回复规划器，令 Flutter 通过 FFI 提交安全页
   规格与用户笔迹边界；保持回复笔画有限且归一化。
2. 用本地 HTTPS/SSE mock 构建 Rust 动态库，验证真实 `Event::Ink → READY → take → completed`
   顺序，并在 Flutter 侧加载动态库而非只依赖 fake。
3. 为多批回复、授权撤回、revision 变化和页面释放补 Flutter 集成测试；在真实访问仓库与
   安全存储完成前，不接入 `ThinkPauseApp`。

#### 后续：先抽离跨平台 Rust 核心

1. 新增独立的 Rust C ABI 层，定义实例创建、配置、批量笔迹输入、提交、轮询事件、获取回复笔画和销毁接口。
2. 保留 JNI 作为旧 Android 应用兼容层，但让 JNI 转调新的 C ABI，而不是继续直接拥有业务状态。
3. 新增 `CoreConfig`，替代 `std::env` 注入 Base URL、API Key、模型、语言和回复长度。
4. 将模型输入改为 PNG 字节数据或宿主提供的临时文件路径。
5. 为 C ABI 增加 Rust 测试：内存释放、配置切换、云端禁用、事件顺序和回复边界。

**完成标准：** Android 原应用仍能构建；Rust 不依赖 Android/JNI 也能运行核心测试。

#### Phase 1：新建 Flutter Android 应用

1. 创建 Flutter 工程和 ThinkPause 设计系统。
2. 根据设计稿实现写作页、设置、隐私同意与日记库；平板使用侧栏，手机使用底部导航/工具栏。
3. 使用 `Listener + CustomPainter` 实现手写画布，处理压感、橡皮、撤销、清空、保存与 PNG 生成。
4. 使用 `AnimationController`/`Ticker` 实现饮墨、思考、模型回复逐笔呈现和淡去。
5. 以 Dart FFI 接入 Rust C ABI；不要把旧 `SurfaceView` 作为 Flutter PlatformView 嵌入。
6. 用 Keystore/Keychain 等安全存储抽象取代 Java-only `AppSettings`。

**完成标准：** Android 真机完成“书写 → 停笔 → 明确同意上传 → 流式回复 → 淡去/保存”端到端流程，且手写无明显掉帧。

#### Phase 2：质量、上架与多端

1. 添加 Flutter 单元、Widget、集成测试，以及 Rust 核心测试。
2. 用真实 Android 平板测试触控、手写笔、横竖屏、多窗口与无网络情况。
3. 配置正式签名、Play App Bundle、多 ABI、R8/资源瘦身、隐私政策和 Data safety 表单。
4. Android 稳定后再扩展 iPad；随后按需求评估 macOS/Windows。

## Flutter 包的既定取舍

| 技术 | 决策 |
|---|---|
| `Listener + CustomPainter` | 核心方案，用于手写与墨迹回复 |
| `AnimationController` / `Ticker` | 核心方案，用于逐笔与淡出动画 |
| Dart FFI + Rust C ABI | 核心方案，用于复用 Rust |
| `signature` | 仅允许用于 POC/MVP 对比；不作为最终手写引擎 |
| `page_flip` | 只可用于只读历史日记的可选翻页动效，不能抢占书写手势 |
| `animated_text_kit` | 仅用于普通提示文案；不能用于模型手写回信 |

## 运行与验证命令

```bash
# Rust 核心测试
cd /Users/tylertang/Developer/ai-coding/MagicPad/riddle-core
cargo test

# 生成 Android arm64 原生库
ANDROID_NDK_HOME=/opt/homebrew/share/android-ndk \
  cargo ndk --target aarch64-linux-android --platform 24 -- build --features android-jni

# 将 .so 拷入 Android 工程后，运行 Android 单元测试并构建 Debug APK
cd /Users/tylertang/Developer/ai-coding/MagicPad/android
./gradlew :app:testDebugUnitTest :app:assembleDebug
```

本机关键环境：

- `ANDROID_NDK_HOME=/opt/homebrew/share/android-ndk`
- `ANDROID_HOME=/opt/homebrew/share/android-commandlinetools`
- `JAVA_HOME=~/Library/Java/jdk-21.0.11+10/Contents/Home`
- AVD：`riddle_test`（Android 34、arm64-v8a、headless）

## 安全交接要求

- 手写内容、截图、模型回复、Base URL 和 API Key 均为敏感数据。
- 云端处理必须保持 opt-in；不得默认上传或为了调试静默上传。
- API Key 不得写入源码、测试快照、日志、文档、Git 历史或截图。
- 后续若再次使用任何曾在聊天、终端或测试中暴露过的实际密钥，必须先由所有者轮换；交接文档中不记录密钥。
- 所有可点按控件必须有可见文本或 `contentDescription`。

## 当前工作区状态

`.gitignore` 将 `Riddle/` 改为根目录锚定的 `/Riddle/`：原规则在大小写不敏感的 macOS
上会错误忽略 `com/riddle/...`。Android Java 源码与测试必须始终纳入 Git，绝不能删除。

提交前执行 `git diff --check`，并确认文档、测试、日志和截图均不包含真实 API Key、手写
内容或模型回复正文。
