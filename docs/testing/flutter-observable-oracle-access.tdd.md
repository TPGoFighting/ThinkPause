# Flutter 可观察 Oracle 授权边界 — TDD Evidence

**日期：** 2026-07-16

**关联检查点：** [Phase 4 可观察 Oracle 授权边界](../migration/phase-4-observable-oracle-access-checkpoint.md)

## 用户旅程

用户在正在等待神谕回复时撤回同意或更换 provider 配置；应用必须立即停止该回合，不展示旧回复，
但不能删除用户自己的手写内容。

## RED / GREEN 证据

| 阶段 | 命令 | 结果 |
|---|---|---|
| RED | `flutter test test/features/oracle/presentation/oracle_writing_page_test.dart` | 同一仓库实例发出拒绝事件后，旧实现未取消 active turn。 |
| GREEN | 同一命令 | 页面订阅代理转发的授权事件，并立即取消 active turn、保留用户笔迹。 |
| 应用验证 | `flutter test test/features/oracle/application/oracle_session_controller_test.dart` | 直接验证 controller 对 replacement event 的订阅和 fail-closed 失效。 |
| 最终验证 | `flutter analyze --no-fatal-infos`、`flutter test --coverage` | 分析通过；50 项测试通过，637/721 行（88.35%）。 |

## 契约

- `changes` 只发出替换后的 `OracleAccess` 快照；调用方必须先使 `currentAccess()` 返回同一快照。
- 授权或 provider 配置改变时 `version` 必须递增。活动 turn 在事件到达时无条件失效；已在途
  的提交和轮询仍由既有 access epoch/version 复核拦截。
- 流 error 也使会话失效。事件和错误都不得携带或记录真实 API Key、PNG、手写内容或回复正文。
- 页面代理在 repository identity 替换后取消旧订阅并转发新仓库事件；会话释放后事件不再触发 FFI。
- 流 error/close 后会话保持 fail-closed，随后新增 revision 也不能 export 或 submit；只有代理
  转发的有效 replacement snapshot 可以恢复会话。静态 fake 使用保持打开的空 broadcast stream，
  不把正常“无变化”误判为授权源失效。
