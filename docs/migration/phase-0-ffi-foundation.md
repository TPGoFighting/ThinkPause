# ThinkPause Flutter 迁移：Phase 0 实施记录

**状态：** 已完成基础边界；尚未具备云端回信能力

**日期：** 2026-07-16

**关联方案：** [`FLUTTER_MIGRATION_PLAN.md`](../../FLUTTER_MIGRATION_PLAN.md)
**测试证据：** [`docs/testing/flutter-ffi-foundation.tdd.md`](../testing/flutter-ffi-foundation.tdd.md)

> 后续 Phase 1 已实现显式 HTTP 配置、轮询文本事件和取消边界；以
> [`phase-1-streaming-worker.md`](phase-1-streaming-worker.md) 为准。

## 本阶段目标

将 Flutter 与 Rust 的跨平台边界从 Android 专属 JNI 中抽离出来，同时不破坏现有 Java `SurfaceView` 应用。Phase 0 只建立可测试的 ABI、Flutter 宿主基础和安全失败语义；不会上传手写页、不会读取或保存 API Key，也不会启动模型请求。

## 已实现架构

```mermaid
flowchart LR
  Flutter["Flutter 写作 UI\nListener + CustomPainter"] --> DartFfi["Dart FFI 绑定"]
  DartFfi --> CAbi["riddle-core C ABI\n每实例句柄 / 轮询"]
  CAbi --> Core["Rust Phase 0\n配置与 PNG 校验"]
  Legacy["原 Java SurfaceView"] --> Jni["现有 JNI（未改动）"]
  Jni --> OldDiary["Legacy Rust Diary"]
```

Flutter 与新 C ABI 不传递完整 ARGB 像素帧。用户笔迹仍由 Flutter 本地绘制；未来 Rust 只会返回紧凑事件、文本及逻辑笔画路径。

## 新增内容

| 范围 | 文件 | 内容 |
|---|---|---|
| Rust ABI | [`riddle-core/src/ffi.rs`](../../riddle-core/src/ffi.rs) | 不透明会话、配置校验、PNG 校验、状态码、轮询接口。 |
| Rust 导出 | [`riddle-core/src/lib.rs`](../../riddle-core/src/lib.rs) | 导出 `ffi` 模块，并保留 JNI 模块。 |
| 契约测试 | [`riddle-core/tests/ffi_contract.rs`](../../riddle-core/tests/ffi_contract.rs) | FFI 生命周期、配置、PNG、状态码和空轮询测试。 |
| Flutter 壳 | [`flutter/lib`](../../flutter/lib) | 应用外壳、无障碍文字控件、本地手写画布。 |
| Dart FFI | [`flutter/lib/core/ffi`](../../flutter/lib/core/ffi) | C ABI 的动态库绑定、配置编码和安全状态映射。 |

## C ABI 契约

| 函数 | 当前语义 |
|---|---|
| `tp_core_create` | 创建独立会话，并同步复制 UTF-8 配置。 |
| `tp_core_configure` | 替换单个会话的配置，不写入进程环境变量。 |
| `tp_core_submit_png` | 校验 PNG 签名、完整帧、IEND、尺寸和像素上限。 |
| `tp_core_poll_event` | 预留轮询式事件通道；本阶段返回 `NO_EVENT`。 |
| `tp_core_destroy` | 销毁会话；调用方必须恰好调用一次。 |

`TpCoreConfig` 中云端启用状态为真时，必须提供符合要求的 HTTPS Base URL、非空 API Key 和模型名称。所有传入的字符串仅在 ABI 调用期间借用，并在 Rust 内同步复制；代码不会记录密钥或页面内容。

### `NOT_READY` 是有意的安全语义

目前尚未将 `CoreConfig` 接入 `HttpOracle` 的显式配置模型，也没有工作线程、取消机制或事件队列。因此合法 PNG 会返回 `TP_STATUS_NOT_READY`，Dart 映射为 `ThinkPauseCoreException('not_ready')`。

这避免了“界面显示已提交、实际没有上传或回复”的假成功。Flutter UI 目前没有调用提交接口。

## Flutter 基础层

- [`WritingCanvas`](../../flutter/lib/features/writing/presentation/writing_canvas.dart) 使用 `Listener` 和 `CustomPainter` 采集压力并本地绘制笔迹。
- 撤销、清空、日记库、设置控件都有可见中文文本；画布带有 `Semantics` 标签。
- [`RiddleCoreFfi`](../../flutter/lib/core/ffi/riddle_core_ffi.dart) 采用轮询，不允许 Rust 在任意原生线程回调 Dart。
- 没有安全存储、云端同意、PNG 导出、擦除、日记迁移或回复动画；它们属于下一阶段。

## 验证结果

| 命令 | 结果 |
|---|---|
| `cd riddle-core && cargo test` | 35 项通过（27 单元 + 8 FFI 集成测试）。 |
| `cd riddle-core && cargo test --features android-jni` | 36 项通过，包含原 JNI 像素打包测试。 |
| `cd riddle-core && cargo build --release` | 成功；确认导出五个 `tp_core_*` 符号。 |
| `cd android && JAVA_HOME=… ./gradlew :app:testDebugUnitTest` | 成功；现有 Android Java 单测未回归。 |

当前机器未安装 Flutter/Dart SDK，故尚未执行 `flutter analyze`、`flutter test` 或真机验证。Rust 工具链也未安装 `rustfmt`、`clippy`、`cargo-llvm-cov` 组件；本阶段不声称格式、静态检查或数值覆盖率已完成。

## 未完成项与下一阶段

1. 把 `HttpOracle` 改为接收 `CoreConfig` 和 PNG 字节，移除新路径对 `std::env` 与文件路径的依赖。
2. 实现带上限的后台任务和轮询事件队列：`thinking`、文本片段、回复笔画、失败、完成、取消。
3. 在撤回同意或配置变更时取消尚未上传的页面，并零化敏感内存。
4. 在 Flutter 中实现明确、可撤回的上传同意，随后实现 PNG 导出和模型回复笔画动画。
5. 安装 Flutter SDK 后补齐 Dart FFI 单测、Widget 测试、Android 平板和 Apple Pencil 集成测试。
6. 在 Flutter Android 稳定后，再评估加密日记迁移、iPad 与桌面端打包。

## Git 检查点

- `7eaafdf test: add FFI contract reproducer`：RED 契约测试。
- `ceb7748 feat: add Flutter FFI migration foundation`：Phase 0 GREEN 实现、Flutter 基础层与测试证据。
