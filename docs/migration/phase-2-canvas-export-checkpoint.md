# Phase 2：用户笔迹 PNG 导出检查点

**日期：** 2026-07-16

**提交：** `2765218 feat: export user ink from canvas boundary`

## 已交付

- `WritingCanvas` 拆分为用户墨迹导出层与回复/输入预览层；受控的
  `WritingCanvasExportBoundary` 只挂在用户层。
- `CanvasPageSubmissionExporter` 仅在内存中生成 PNG 与逻辑尺寸，不写文件、不截取全页、
  不持久化或记录任何笔迹数据。
- 导出在实际栅格化前限制 16 MiB PNG、4 Mi 物理像素、4096 单边与 1–2 像素比，并在完成
  下一帧后再捕获，避免超大位图和上一帧截图。
- 页面、exporter 与测试均使用同一个导出边界令牌；工具栏、状态和神谕回复不会进入 PNG。

## 验证

- `flutter analyze --no-fatal-infos`：通过。
- `flutter test --coverage`：36 项通过，480/546 行，87.91%。
- 专项测试覆盖内存 PNG、未挂载、回复隔离、PNG 上限、像素比和栅格预算。

## 后续阶段

本地组合体已在 [Phase 3：Oracle 写作页本地装配](phase-3-oracle-writing-composition-checkpoint.md)
交付：它让页面、导出器和会话共享一个 boundary，并用 fake 验证自动回合。`ThinkPauseApp`
仍未接入真实 core、凭据或网络；下一步是可撤回授权边界和 Rust FFI v2 回复笔画读取。
