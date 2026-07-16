# Phase 3：授权撤回竞态加固检查点

**日期：** 2026-07-16

**提交：** `638c92f feat: compose oracle writing session`

## 已完成

- 交付 `OracleWritingSession` 与 `OracleWritingPage`：页面、用户墨迹 PNG exporter 和会话控制器
  共享唯一的 `WritingCanvasExportBoundary`；应用壳仍不构造真实 FFI、服务地址或凭据。
- 授权仓库替换不会丢失本地笔迹或销毁同一 core；访问变化会使活动回合失效，保留用户手写内容。
- `OracleSessionController` 为授权撤回增加失效代际和版本复核，覆盖三类异步窗口：
  1. native `submitPage` 在途时撤回；返回的 turn 会被取消，不能进入活动状态。
  2. 同一授权仓库实例版本变化；下一次轮询在调用 native 前失效 turn。
  3. native `pollEvent` 在途时撤回；返回的旧回复事件会被丢弃，不能追加到画布。
- 无同意时仍不会导出 PNG、创建/配置 core 或提交页面；所有测试使用内存 fake，不访问网络。

## 验证

- `flutter analyze --no-fatal-infos`：通过。
- `flutter test --coverage`：45 项通过，598/677 行，88.33%。
- 代码与安全复审均无残余 P0/P1；验证详情见
  [Oracle 写作页装配 TDD](../testing/flutter-oracle-writing-composition.tdd.md)。

## 下一步

后续的可观察授权边界已在
[Phase 4：可观察 Oracle 授权边界](phase-4-observable-oracle-access-checkpoint.md) 落地；真实
设置仓库、安全存储和 Rust FFI v2 仍待实现。
