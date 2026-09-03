# Phase 4：可观察 Oracle 授权边界检查点

**日期：** 2026-07-16

## 已交付

- `OracleAccessRepository` 新增 `changes` 流契约：生产者先更新 `currentAccess()` 可见快照，
  再发出替换快照；每次授权或 provider 配置替换必须递增 `OracleAccess.version`。
- `OracleSessionController` 在构造时订阅该流。任意数据事件或流错误都会 fail-closed 调用
  `invalidateAccess()`，推进失效代际、取消活动 native turn、清除未完成回复并保留用户笔迹。
- `OracleWritingPage` 的仓库代理会转发当前仓库的流，并在父级替换仓库时解绑旧流、绑定新流；
  迟到的旧仓库事件用 generation 忽略。
- 会话释放时同步标记为 disposed，并取消授权流订阅；后续事件不能触发新的 FFI 操作。

## 边界与未接入能力

- 仍未接入真实设置仓库、安全存储、凭据、网络或 Rust FFI；所有测试为内存 fake。
- 流 error 或 close 视为未知/不安全状态并使会话持续拒绝新提交；只有收到一个替换后的有效
  snapshot 才能恢复。生产设置实现必须保证每次有效配置变化递增 `version`，且不得把 API Key
  或手写数据放入 stream event、日志或诊断信息。

## 验收范围

- 同一仓库实例发送拒绝事件时，页面无需重建、无需等待轮询，即取消活动回合并保留用户笔迹。
- application 单元测试直接验证会话对 replacement event 的订阅；既有提交在途/轮询在途的
  失效代际保护继续生效。
- 流 close 后新增手写 revision 的回归测试断言不会再 export、create/configure 或 submit，避免
  用缓存的 granted 快照恢复云端处理。
- 最终验证：`flutter analyze --no-fatal-infos` 通过；`flutter test --coverage` 50 项通过，
  行覆盖率 637/721（88.35%）。

## 后续建议

实现真实的设置/引导访问仓库时，使用安全存储取得运行时配置、仅在用户明确同意后发出 granted
快照；随后再推进 Rust FFI v2 的受限回复笔画读取。真实网络接入仍应放在这两个边界之后。
