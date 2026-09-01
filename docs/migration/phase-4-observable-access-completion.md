# Phase 4：可观察授权边界完成记录

**日期：** 2026-07-16

**提交：** `ef569b4 feat: observe oracle access changes`

## 本轮结果

- 将 `OracleAccessRepository` 从单次拉取边界扩展为长期 `changes` 流；流事件、错误和关闭都
  不能让已撤回的授权继续处理笔迹。
- 会话和页面代理分别处理同一仓库实例变化、仓库替换、提交在途和轮询在途等异步窗口；失效时
  取消 native turn、丢弃旧回复，始终保留用户笔迹。
- 授权流异常结束后，后续新笔迹仍拒绝导出/提交；有效 replacement snapshot 才能恢复。
- 未新增真实 API Key、网络客户端、日志或笔迹落盘路径。

## 验证快照

- `flutter analyze --no-fatal-infos`：通过。
- `flutter test --coverage`：50 项通过，637/721 行，88.35%。
- 代码与安全复审已关闭 P0/P1；生成的 `.dart_tool/` 与 `coverage/` 未纳入提交。

## 后续执行项

下一项按迁移计划推进 Rust C ABI v2：设计并落地受限的回复笔画批读取与 `reply-ready` 事件，
先用 Rust 单元测试验证事件顺序、短缓冲重试、批大小和取消后的旧回合隔离；Flutter 只消费
归一化坐标，暂不接入真实网络或生产凭据。
