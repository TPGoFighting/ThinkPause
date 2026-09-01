# Rust FFI 回复笔画批读取 — TDD 记录

**日期：** 2026-07-16

**关联迁移：** [Phase 5A 回复笔画批读取传输边界](../migration/phase-5-reply-stroke-batch-transport.md)

| 阶段 | 命令 / 行为 | 结果 |
| --- | --- | --- |
| RED | `cargo test ffi::tests::reply_batches_are_fifo_and_short_buffers_do_not_consume_them --lib` | 预期失败：回复批类型、ready 事件、读取函数和 fixture 入队边界都不存在。 |
| GREEN | 同一测试 | 通过：ready 事件零 payload；`null + 0` 返回精确 `(1, 2)` 需求；足量重试读到相同批次；成功后再次读取为 `NO_EVENT`。 |
| 取消 | `cargo test ffi::tests::cancelling_an_announced_reply_batch_prevents_late_reads --lib` | 通过：公告后取消，后续读取不返回旧笔画。 |
| worker 接线 | `polling_a_queued_stream_is_ordered_and_reply_batches_delay_completion` | 通过：本地 `Event::Ink` 不泄露明文，直接产生 READY；成功读取有限、归一化的笔画后才可得到 completed。 |
| 回归 | `cargo test ffi::tests --lib` 与 `cargo test --test ffi_contract` | 分别通过 10 项和 8 项，包括既有 thinking/失败/取消与 C ABI 契约。 |

测试只使用内存 channel 与本地笔画 fixture；不启动 HTTP listener、不读取真实手写页，亦不使用
模型密钥。下阶段将把当前居中逻辑画布规划替换为包含 Flutter 安全页规格和用户笔迹边界的规划器。
