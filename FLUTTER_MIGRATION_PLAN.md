# ThinkPause Flutter 跨平台迁移结论与方案

> 本文是 ThinkPause 从当前 Android 原生实现迁移到 Flutter 的架构决策记录。
> 结论基于现有 Java `SurfaceView`、Rust `riddle-core`、JNI 桥接与加密本地存储实现。

## 最终结论

迁移到 Flutter **可行，且值得做**，但不应把当前 Android `SurfaceView` 简单嵌入 Flutter。

推荐采用渐进式迁移：

1. Flutter 重写 UI、手写画布、本地日记、设置与隐私同意流程。
2. 保留 Rust `riddle-core` 的模型请求、SSE 流解析、回复规划与手写字形能力。
3. 用稳定的 C ABI + Dart FFI 替代 Android 专属 JNI 桥接。
4. 首先交付 Android 手机与平板，再扩展 iPad 和桌面端；Web 单独立项。

这能保留已验证的核心体验，同时解除 Java/Android/JNI 对产品多端演进的限制。

## 当前架构

```mermaid
flowchart LR
  A["Java Activity / 设置 / 日记库"] --> B["DiaryView / SurfaceView"]
  B -->|"MotionEvent、压感、历史采样"| C["Android JNI 裸桥接"]
  C --> D["Rust riddle-core"]
  D --> E["笔迹状态机 / PNG / 手写合成"]
  E --> F["视觉模型 API / SSE"]
  F --> D
  D -->|"完整 ARGB 像素帧"| C
  C --> B
  A --> G["Android Keystore + AES-GCM"]
```

### 当前技术栈

| 层级 | 实现 |
|---|---|
| Android UI | Java 原生 View，以代码构建 `Activity` 与 `SurfaceView` |
| 手写输入 | `MotionEvent`、压感、历史采样、`requestUnbufferedDispatch()` |
| 渲染 | Rust 每帧产出 1620×2160 ARGB 数据，经 JNI 转为 Java `Bitmap` 并绘制到 `SurfaceView` |
| 核心 | Rust `riddle-core`：笔迹、状态机、淡出、模型回信手写化 |
| AI | `ureq + rustls` 调用 OpenAI-compatible 视觉 Chat Completions，SSE 流式输出 |
| 原生桥接 | 手写 JNI vtable，`cdylib`，当前只打包 `arm64-v8a` |
| 设置与密钥 | `SharedPreferences`；Android Keystore AES-GCM 加密 API Key |
| 本地日记 | Java 加密仓库，数据置于 Android no-backup 目录 |
| 构建 | Gradle、Java 17、SDK 35、NDK、`cargo-ndk` |

## 迁移目标架构

```mermaid
flowchart TB
  UI["Flutter / Dart UI\n手机、平板、桌面自适应"] --> Canvas["Listener + CustomPainter\n即时笔迹、擦除、动画"]
  UI --> Store["Dart Repository\n设置、加密日记、隐私同意"]
  UI --> FFI["Dart FFI"]
  Store --> Secure["Keystore / Keychain / OS Secret Store"]
  FFI --> CAPI["稳定 C ABI"]
  CAPI --> Core["Rust riddle-core"]
  Core --> AI["视觉模型流式 API"]
```

### Flutter 端职责

- 使用 `Listener` 获取原始触摸、手写笔和压感事件。
- 使用 `CustomPainter` 直接绘制用户笔迹、纸张、橡皮擦、模型回信和淡出动画。
- 用 `AnimationController` / `Ticker` 驱动“饮墨、思考、逐笔回信、淡去”。
- 用 `LayoutBuilder`、`MediaQuery` 以可用宽度决定手机底栏或平板侧栏，而非硬编码“是否平板”。
- 将当前页导出为 PNG 字节数据，经 FFI 交给 Rust 上传至用户明确同意的视觉模型服务。

### Rust 端职责

- 保留模型协议适配、视觉请求、SSE 流解析、超时、回复安全边界与回复手写规划。
- 改为导出平台无关的 C API，例如：
  - `tp_core_create` / `tp_core_dispose`
  - `tp_core_configure`
  - `tp_core_feed_points`
  - `tp_core_commit`
  - `tp_core_poll_events`
  - `tp_core_take_reply_strokes`
- 将当前 `std::env` 配置改为显式 `CoreConfig`；不得通过全局环境变量传递 Base URL、API Key 或模型。
- 将固定屏幕尺寸和 Android 专属 PNG 路径改为逻辑坐标、宿主提供的 PNG 字节数据或临时路径。

## 核心技术决策

### 不传输完整像素帧

当前单帧为 1620×2160 ARGB，约 14 MB。继续把这样的帧跨边界传到 Flutter，会重复现有 JNI + `Bitmap` 架构的性能瓶颈。

最终方案是：Flutter 绘制用户笔迹与视觉动画；Rust 仅输出状态、流式文本和回复笔画/路径数据。这样既保证手写跟手，也保留当前的回复风格。

### 不保留 JNI 作为跨平台边界

JNI、`Java_com_*` 导出名、Android `JNIEnv` vtable 与静态全局 Diary 都是 Android 专属。迁移时以 C ABI 作为唯一核心边界，Dart 使用 FFI 调用；仅在密钥库、系统分享、权限等平台能力上使用 Platform Channel 或各平台插件。

### 安全与隐私保持不降级

- 云端功能默认关闭。
- 每次上传手写页前必须已有明确、可撤回的用户同意。
- API Key 永不写入源代码、日志、分析平台或错误提示。
- Android 使用 Keystore，iOS/macOS 使用 Keychain，Windows 使用系统凭据库。
- 本地日记继续加密，并提供清除全部数据的明确入口。

## Flutter 包的取舍

| 包或技术 | 决策 | 原因 |
|---|---|---|
| `Listener + CustomPainter` | **核心采用** | 支持低延迟手写、压感、橡皮、长页面、逐笔绘制和按设计稿定制 |
| `AnimationController` / `Ticker` | **核心采用** | 能精确驱动流式回复、淡出和纸张效果 |
| Dart FFI + Rust C ABI | **核心采用** | 可复用 Rust 能力，避免高频数据经 Platform Channel 序列化 |
| `signature` | 仅 POC / 早期 MVP 可用 | 适合快速验证签名、撤销和 PNG 导出；不作为最终手写引擎，以免限制压感、流式笔画和自定义效果 |
| `page_flip` | 可选，仅日记阅读页 | 可为只读历史日记增添翻页体验；不能包住书写页，也不能与手写拖动手势竞争 |
| `animated_text_kit` | 可选，仅普通文案 | 适合欢迎语或加载提示；不适合“墨迹逐笔出现并淡去”的模型回信 |

## 分期实施计划

### Phase 0：核心脱钩

1. 从 `riddle-core` 分离 Android JNI 代码与通用核心。
2. 定义、测试 C ABI 和内存所有权规则。
3. 将 API 配置从环境变量迁移到 `CoreConfig`。
4. 将固定画布/文件路径改为平台无关接口。

验收：Rust 单元测试通过；Android 现有实现仍可正常构建和运行。

### Phase 1：Flutter Android 功能等价

1. 新建 Flutter 应用和基础设计系统。
2. 落地 ThinkPause 写作页、隐私同意、设置、日记库。
3. 实现 Flutter 手写画布，完成触摸、手写笔、压感、撤销、橡皮与 PNG 截图。
4. 通过 FFI 接入 Rust 模型流与回复笔画。
5. 在 Android 手机和真实平板上验证跟手、回复、淡出和离线状态。

验收：不依赖 Java `SurfaceView`；用户完成“书写 → 停笔 → 同意上传 → 流式回信 → 淡去/保存”的完整流程。

### Phase 2：iPad / iPhone

1. 编译并打包 Rust iOS 静态库。
2. 对 Apple Pencil 的压感、倾角、取消事件和后台恢复做真机测试。
3. 用 Keychain 替代 Android Keystore，实现相同的密钥和日记安全语义。

### Phase 3：桌面端

1. 支持 macOS，随后评估 Windows。
2. 补齐鼠标、触控板、键盘快捷键与窗口化布局。
3. 使用系统安全存储，并区分桌面端的文件导入/导出权限。

### Phase 4：Web（单独立项）

Web 不能直接复用 `dart:ffi`。同时浏览器不适合安全保存用户 API Key，也会受到 CORS 与图像上传限制。

只有在明确建设服务端模型代理、账号体系、限流与 Web/WASM 核心后，才启动 Web 版本。

## 可行性与风险

| 目标 | 可行性 | 主要风险 |
|---|---:|---|
| Flutter Android 手机/平板 | 高 | 真机手写延迟、压感差异、回复动画性能 |
| iOS/iPadOS | 中高 | Apple Pencil 真机验证、Rust iOS 打包、Keychain 迁移 |
| macOS/Windows | 高 | 输入方式、系统安全存储、桌面交互密度 |
| Web | 低至中 | FFI 不可用、密钥安全、CORS、服务端成本 |

粗略估算：一名熟悉 Flutter 和 Rust 的工程师完成 Android Flutter 功能等价约需 4–6 人周；加入 iPad 与跨平台安全存储约需 8–12 人周。该估算不包含后端账号、支付、模型代理或 Web 产品建设。

## 最终推荐

**立即启动 Flutter Android 平板/手机迁移，但以 Rust 核心复用为前提。**

不要把 `signature`、`page_flip` 或 `animated_text_kit` 当作应用架构：它们只能缩短局部 UI 开发时间。ThinkPause 的产品壁垒是“低延迟手写 + 私密本地优先 + 模型回信以墨迹呈现”，因此核心必须由 Flutter 自绘画布、平台安全存储和 Rust FFI 共同承担。
