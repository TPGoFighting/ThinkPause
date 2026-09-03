# Flutter Oracle 写作页装配 — TDD Evidence

**日期：** 2026-07-16

**关联检查点：** [Phase 3 Oracle 写作页本地装配](../migration/phase-3-oracle-writing-composition-checkpoint.md)

## 范围

本轮将已有的画布导出器和会话控制器组合为 `OracleWritingSession` 与
`OracleWritingPage`。页面宿主只接收调用方提供的 `ThinkPauseCore` 和
`OracleAccessRepository`；它不提供默认服务、真实凭据或网络客户端。

## RED / GREEN 证据

| 阶段 | 命令 | 结果 |
|---|---|---|
| RED | `flutter test test/features/oracle/presentation/oracle_writing_page_test.dart` | 失败：`OracleWritingPage` 的 import 与类型不存在。 |
| GREEN | 同一命令 | 自动回合经同意门导出用户画布并提交给 fake core；卸载取消回合、释放 core 且停止轮询。 |
| 组合验证 | `flutter test test/features/oracle/application/oracle_writing_session_test.dart test/features/oracle/presentation/oracle_writing_page_test.dart` | 6 项通过：拒绝授权、自动共享 boundary 提交、生命周期清理、授权替换保留笔迹、同 core 复用与撤回取消。 |
| 最终验证 | `flutter analyze --no-fatal-infos`、`flutter test --coverage` | 分析通过；45 项测试通过，598/677 行（88.33%）。 |

## 关键断言

- `OracleWritingSession` 创建的 boundary 同时挂在 `WritingPage` 和 PNG exporter 上；页面
  仍只导出用户墨迹层。
- `OracleWritingPage` 的自动防抖路径使用本地 fake core 验证实际 PNG 提交；无同意路径不会
  export、create/configure 或 submit。
- `Timer.periodic` 只有活动 turn 时调用 `pollOnce()`，并以单飞标记拒绝重入；页面卸载后取消
  定时器，并释放会话以取消 active turn 与销毁 core。
- 父级替换访问仓库或时序参数时，宿主保留 document 与同一 core，并切换受控访问仓库代理；
  访问变为拒绝会取消活动 turn，但不清除用户笔迹。仅 core identity 变化会释放旧会话。测试
  覆盖允许→拒绝的零提交/保留笔迹、允许→允许的 core 复用，以及撤回取消 active turn。
- `OracleSessionController` 为访问失效维护单调代际；专门的 delayed-submit 测试覆盖“native
  submit 已开始 → 撤回 → 返回 turn ID”，断言返回 turn 会被取消且不会成为当前回合。
- 活动 turn 记录 access version；同一仓库实例从 granted v1 变为 denied v2 的单元测试覆盖
  下一次 `pollOnce()` 取消 turn。另一个 delayed-poll 测试覆盖“poll 已发出 → 撤回 → 回复
  事件返回”；事件会被丢弃，turn 被取消且不会追加回复笔迹。
- 测试使用占位配置和内存字节，不包含真实密钥、用户笔迹、截图或网络请求。

## 未覆盖的生产接入

本轮尚未引入真实 FFI、访问仓库、网络或安全存储。授权撤回仍缺少主动通知边界；在该边界与
回复笔画 FFI v2 完成前，`ThinkPauseApp` 必须维持纯本地 `WritingPage`。
