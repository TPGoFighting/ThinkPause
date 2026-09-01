# Phase 5A — 回复笔画批读取传输边界

**日期：** 2026-07-16

**关联计划：** [Flutter 神谕完整界面计划](flutter-oracle-complete-ui-plan.md)

## 本轮完成

在不改变 `TpCoreConfig` 的内存布局或既有状态码的前提下，将 C ABI 版本提升为 **v2**，
并增加可选的回复笔画批读取能力。v1 host 会在创建时被拒绝，避免接到未知 ready 事件后
卡住回合：

- `tp_core_capabilities()` 返回 `TP_CAPABILITY_REPLY_STROKES`；
- `TP_EVENT_REPLY_STROKES_READY`（值为 `5`）是零 payload 事件，指向一个可读取批次；
- `tp_core_take_reply_strokes(...)` 通过连续的 stroke/point 输出数组读取一个 FIFO 批次；
- 所有跨 ABI 的点均为归一化 `x/y/pressure`，路径通过 `first_point + point_count`
  引用本次 point 数组；
- Rust 以已有字体光栅化/细化/描边链路把 `Event::Ink` 转为最多 16 批、每批至多 64 条
  stroke / 4096 个 point 的有界、归一化笔画；
- Flutter 绑定以可选符号查询兼容旧动态库。收到 ready 后，绑定在同一次 `pollEvent()`
  调用内执行“探测容量 → 分配 → 读取”，并返回现有的 `CoreEventKind.replyStrokes`，
  因而不需要改变页面协调器或其 fake 的事件契约。

## 不可变语义

1. `READY` 只公告一个批次；成功读取前不会推进下一条 worker 事件。
2. `null + 0` 可用于容量探测。任一数组容量不足时返回
   `TP_STATUS_BUFFER_TOO_SMALL`，回填精确所需 stroke/point 数量，但不消费或部分写入批次。
3. 成功读取才消费队首批次；读取不存在的批次返回 `TP_STATUS_NO_EVENT`。
4. `cancel(turnId)` 会清除 prepared event、未读批次及公告状态，取消后不允许读取旧笔画。
5. Rust 在复制前复核 width、point 数量、有限数值和 `[0,1]` 坐标/压力，避免把 NaN、
   Inf 或无效结构跨过 FFI。
6. v2 不再为 `Event::Ink` 发送明文 `TP_EVENT_TEXT` payload；模型回复在 Rust 内立即转换为
   几何笔画。超出文字、布局或累计批次限制时只发送稳定的 `reply_too_large` 错误类别。

## 本轮范围与下一阶段

这一小步建立并验证**批传输契约**，并让本地 worker 的 `Event::Ink` 通过已有的字体
光栅化/细化/描边链路产生 `READY` 批次。该路径没有触发真实 HTTP、真实页面或模型凭据；
模型明文不会跨越新的 FFI 回答路径。

当前转换仍使用中间逻辑画布的居中布局，且尚不接收 Flutter 当前用户笔迹的安全区域。
下一步必须抽出不依赖 `diary.rs` 固定屏幕尺寸的纯 Rust 回复规划器，输入安全页规格和
用户笔迹边界，输出有明确上限、有限且归一化的笔画批；然后补齐：

- `thinking → ready → take → completed` 的完整回合顺序测试；
- 单批/整回合的 stroke 与 point 上限测试；
- Flutter 端仅绘制当前 turn、当前授权版本的批次测试；
- 真机/动态库集成验证。

## 验证记录

- RED：新增测试在 ABI 类型、事件常量和读取函数不存在时未能编译。
- GREEN：`cargo test ffi::tests --lib` 通过 10 项，覆盖真实 `Event::Ink → READY → take`
  顺序、短缓冲不消费、FIFO 批读取、取消清理和既有事件序列；`cargo test --test ffi_contract`
  通过 8 项既有 C ABI 契约测试。
- 格式：`rustfmt src/ffi.rs` 已执行；`dart format --set-exit-if-changed` 通过。
- Flutter 静态分析：`flutter analyze --no-fatal-infos` 通过，无问题。
- 全量 Flutter 测试在受限沙箱中无法绑定 `127.0.0.1:0`；申请非沙箱重跑被运行环境的用量
  限制拒绝，尚不能把该阻塞归因于项目代码。
- `cargo clippy --lib -- -D warnings` 仍被既有 `lib.rs`、`diary.rs`、`ink.rs`、`oracle.rs`
  与 `script.rs` 的 10 条仓库级 lint 阻塞；本轮 `ffi.rs` 未产生额外 clippy 诊断。
