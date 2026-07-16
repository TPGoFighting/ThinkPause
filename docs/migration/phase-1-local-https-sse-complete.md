# Phase 1 本地 HTTPS/SSE 工作器补强完成记录

**日期：** 2026-07-16
**范围：** `riddle-core` 的受控本地 HTTPS/SSE 验证与流式错误边界
**关联阶段：** [Phase 1 流式工作器](phase-1-streaming-worker.md)

## 完成结果

Rust 工作器现在有一个仅测试可用的 localhost HTTPS/SSE fixture。每次测试都会
在内存中生成证书，并只把该证书注入测试 `ureq::Agent` 的信任根；不会修改系统
证书、不会使用真实 API Key、不会上传真实手写页，也不会访问外部模型服务。

同时修复了两个流式边界：

- OpenAI SSE 在没有 `[DONE]` 时不再把部分文本当作已完成回复，而是返回
  `stream_incomplete`。
- 宿主取消或释放事件接收器后，工作线程在第一次投递失败时立即停止解析后续 SSE
  帧，避免保留更多模型输出。

## 已验证的行为

- HTTPS POST 包含预期的 OpenAI 路径、假凭据、`stream:true` 与 PNG data URI。
- SSE 文本按顺序转为事件，`[DONE]` 后关闭工作器。
- HTTPS 503 进入失败路径；C ABI 对宿主仅暴露 `request_failed`，不传递提供商正文。
- 有界通道保留 65 个顺序事件，不会以错误完成替代背压。
- 截断 SSE 映射为 `stream_incomplete`。
- 取消后的事件 sink 不再读取或解析后续 SSE 帧。

## 验证证据

| 命令 | 结果 |
|---|---|
| `cd riddle-core && cargo test` | 46 项通过（38 单元 + 8 C ABI 集成）。 |
| `cd riddle-core && cargo test --features android-jni` | 47 项通过（39 单元 + 8 C ABI 集成）。 |
| `cd riddle-core && cargo build --release` | 成功。 |
| `cd riddle-core && rustfmt --check src/oracle.rs src/ffi.rs` | 成功。 |
| `cd riddle-core && cargo clippy -- -D warnings …` | 成功；既有基线告警已显式豁免。 |
| `cd riddle-core && cargo llvm-cov --fail-under-lines 80` | 全仓 62.13%，未达到 80% 门槛。 |

详细 RED/GREEN 记录与测试名见
[phase-1-local-https-sse.tdd.md](../testing/phase-1-local-https-sse.tdd.md)。

## 未完成项

- localhost fixture 尚未从正在运行的 socket 直接驱动 `tp_core_cancel`；C ABI 的取消
  后事件清除和重新配置由现有单元测试覆盖。
- Flutter/Dart SDK 仍不可用。Rust 的 `rustfmt`、`clippy`、`llvm-tools-preview` 与
  `cargo-llvm-cov` 已安装；全仓覆盖率仍需提升到 80%。
- Flutter 写作页尚未导出 PNG、调用 FFI 或显示逐笔回信；下一步从
  `WritingDocumentController` 状态边界开始。

## 工作区说明

本完成记录与测试证据仅覆盖本次 Rust HTTPS/SSE 范围；checkpoint 不包含既有
Android JNI 或其他未提交工作区改动。
