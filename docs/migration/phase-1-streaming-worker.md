# ThinkPause Flutter 迁移：Phase 1 流式工作器

**状态：** Rust 流式边界完成；Flutter UI 尚未实际调用云端

**日期：** 2026-07-16

**前置阶段：** [`phase-0-ffi-foundation.md`](phase-0-ffi-foundation.md)

**测试证据：** [`docs/testing/flutter-ffi-phase-1.tdd.md`](../testing/flutter-ffi-phase-1.tdd.md)

## 本阶段目标

让新 Flutter C ABI 能以实例级配置和 PNG 字节启动视觉模型请求，并以轮询事件返回状态和文本。旧 Java/JNI 路径继续使用其环境变量和文件路径兼容实现，不与新路径共享进程级配置。

## 当前数据流

```mermaid
sequenceDiagram
  participant UI as Flutter 页面
  participant FFI as Dart FFI
  participant Core as Rust CoreSession
  participant HTTP as HttpOracle

  UI->>UI: 用户明确同意本页云端处理
  UI->>FFI: submitPage(PNG bytes)
  FFI->>Core: tp_core_submit_png
  Core->>HTTP: 显式 CoreConfig + PNG bytes
  FFI->>Core: tp_core_poll_event
  Core-->>FFI: thinking / text / completed / failed
  FFI-->>UI: 紧凑事件，不传像素帧
```

当前 Flutter 页面只完成同意/撤回 UI，尚未收集 PNG、加载安全配置或调用 FFI，因此不会发出网络请求。

## Rust 变更

| 范围 | 实现 |
|---|---|
| 显式 HTTP 配置 | [`HttpOracleConfig`](../../riddle-core/src/oracle.rs) 提供 Base URL、API Key、模型、语言和回复长度。`HttpOracle::from_config` 不读取环境变量。 |
| PNG 字节输入 | `HttpOracle::ask_png_bytes` 直接接收宿主复制的 PNG，不再依赖 Android 临时路径。 |
| 有界事件 | FFI 使用容量为 64 的 `SyncSender`；模型线程在宿主未轮询时受到背压，不会静默截断后误报完成。 |
| FFI 状态 | `thinking`、`text`、`completed`、`failed`；文本和错误类别以 UTF-8 载荷返回。 |
| 单活跃回合 | 一次会话只能有一个活跃 turn；提交或配置替换在活跃时返回 `TP_STATUS_TURN_ACTIVE`。 |
| 取消 | `tp_core_cancel(handle, turn_id)` 停止后续事件并丢弃队列。它不能撤回已经通过 HTTPS 发出的页面。 |
| 大小边界 | 流式累计文本和单事件均限制在 32 KiB；超过上限产生 `response_too_large`，不转发提供商正文。 |
| 不支持的后端 | 新 FFI 路径拒绝 `/anthropic` 和 OpenRouter 推断路径，因为现有 Anthropic 分支不发送图像，不能假装理解手写页。 |

## C ABI 事件与状态

| 常量 | 值 | 语义 |
|---|---:|---|
| `TP_EVENT_THINKING` | 1 | 请求已创建，等待模型流。 |
| `TP_EVENT_TEXT` | 2 | 一段可显示的流式文本。 |
| `TP_EVENT_COMPLETED` | 3 | 正常完成，无载荷。 |
| `TP_EVENT_FAILED` | 4 | 稳定错误类别，例如 `request_failed` 或 `response_too_large`。 |
| `TP_STATUS_TURN_ACTIVE` | 7 | 已有活跃回合；调用方必须轮询结束或取消。 |

`tp_core_poll_event` 支持两次读取：先以零容量读取元数据，若返回 `TP_STATUS_BUFFER_TOO_SMALL`，按 `required_payload_len` 分配缓冲区后重试。缓冲区不足不会消费该事件。

## Flutter 同意状态

新增 [`cloud_consent`](../../flutter/lib/features/cloud_consent) 页面级内存态：

- 默认“本页仅保留在设备上”。
- 用户必须在可见对话框中确认“我同意上传本页”后，提交按钮才可用。
- 可以立即撤回；组件自身会在未同意时禁用提交，不能依赖父组件的回调约束。
- 目前点击提交只显示“未上传内容”的提示，避免在缺少安全存储、PNG 导出和配置页时误触发网络。

## 验证结果

| 命令 | 结果 |
|---|---|
| `cd riddle-core && cargo test` | 46 项通过（38 单元 + 8 集成）。 |
| `cd riddle-core && cargo test --features android-jni` | 47 项通过，包含原 JNI 像素打包测试。 |
| `cd riddle-core && cargo build --release` | 成功；导出 `tp_core_create/configure/submit_png/poll_event/cancel/destroy`。 |
| `cd android && JAVA_HOME=… ./gradlew :app:testDebugUnitTest` | 成功；旧 Android 应用未回归。 |
| `cd riddle-core && rustfmt --check src/oracle.rs src/ffi.rs` | 成功；仅检查本阶段改动文件，避免重写既有格式差异。 |
| `cd riddle-core && cargo clippy -- -D warnings …` | 成功；对既有的 6 类基线告警作显式豁免，其余告警视为错误。 |
| `cd riddle-core && cargo llvm-cov --fail-under-lines 80` | 未达标：全仓行覆盖率 62.13%，主要未覆盖代码在未触碰的 UI/绘制模块。 |

Flutter/Dart SDK 不在本机环境中，因此未运行 `flutter analyze`、`flutter test` 或设备端测试。Rust 的 `rustfmt`、`clippy`、`llvm-tools-preview` 和 `cargo-llvm-cov` 已安装并完成上述检查。

## 已知限制与下一步

1. Flutter 尚未实现 PNG 导出、安全存储和配置表单，尚未调用实际 Rust 工作器。
2. 当前只返回文本事件；回复的逻辑笔画路径和 Flutter 逐笔动画仍未实现。
3. 取消会停止本地事件，但无法撤回已经上传的页面；UI 必须在上传前获取同意。
4. 已用可控本地 HTTPS/SSE mock 覆盖真实 PNG 请求、SSE 文本顺序、HTTP 错误与有界队列背压（见 [`phase-1-local-https-sse.tdd.md`](../testing/phase-1-local-https-sse.tdd.md)）。仍需让 mock 驱动进行中的 `tp_core_cancel` 联调；现有 C ABI 单元测试已覆盖取消后的事件丢弃与重新配置。
5. 安装 Flutter SDK 后补 Dart FFI、同意组件、写作页 PNG 导出与 Android 平板集成测试。

## 交接状态

- Rust C ABI 的流式请求 worker、事件轮询、取消与页面级云端同意机制已经完成；Flutter 当前仅呈现同意状态，尚未实际调用 FFI 或上传页面图像。
- 本阶段没有使用真实 API Key、真实用户手写内容或外部模型服务进行端到端请求验证；后续联调应先使用本地 HTTPS/SSE mock 服务。
- `flutter`/`dart` 仍不可用，因此 Flutter 静态检查、Widget 测试和设备端测试仍待补齐。Rust 工具链已安装；全仓覆盖率基线为 62.13%，尚未达到 TDD 目标的 80%。
- 迁移期间保留了既有 Android JNI 调用链；工作区内原有的 Android 源码、`HANDOFF.md`、`FLUTTER_MIGRATION_PLAN.md` 和 `.gitignore` 未被本阶段修改。

## Git 检查点

- `ae750cd feat: add consent-gated streaming FFI worker`：Phase 1 的 Rust worker、Flutter 同意界面、FFI 合约测试与阶段文档。
