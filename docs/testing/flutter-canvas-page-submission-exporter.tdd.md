# Flutter 画布 PNG 导出器 — TDD Evidence

**日期：** 2026-07-16

**关联计划：** [Flutter 神谕完整界面计划](../migration/flutter-oracle-complete-ui-plan.md)

## 范围

本轮实现 `CanvasPageSubmissionExporter`：它只从 `WritingCanvas` 的用户墨迹
`RepaintBoundary` 捕获 PNG，并且只在内存中返回 `PageSubmission`。导出器不写文件、不做
全页截图、不持久化或记录 PNG，也不调用 FFI 或网络。

`WritingCanvasExportBoundary` 是页面和 exporter 共享的受控令牌；`WritingPage` 持有稳定的
令牌并把它传给画布。用户墨迹层位于边界内，神谕回复、正在输入预览、状态、AppBar 和工具
栏都位于边界外。

## RED / GREEN 证据

| 阶段 | 命令 | 结果 |
|---|---|---|
| RED | `flutter test test/features/oracle/application/canvas_page_submission_exporter_test.dart test/features/writing/presentation/writing_page_test.dart` | 失败：导出器、画布 boundary key 和页面接线尚不存在。 |
| GREEN | 同一命令 | 导出成功、未挂载、回复隔离、PNG 上限、像素比和像素预算测试通过。 |
| 内存 RED | exporter 专项测试 | 新增超像素比/超像素预算断言，初始 API 不支持预算且不限制比率。 |
| 内存 GREEN | exporter 专项测试 | 物理尺寸检查在 `toImage` 之前完成。 |
| 最终验证 | `flutter analyze --no-fatal-infos`、`flutter test --coverage` | 分析通过；36 项测试通过，480/546 行（87.91%）。 |

## 导出安全约束

- 只接受非空用户快照；未挂载、尺寸无效、待绘制、渲染/编码失败都使用无敏感错误码失败。
- 逻辑边长上限 16384；物理边长上限 4096；总物理像素上限 4 Mi；像素比只允许 1–2。
  这些检查在 `RenderRepaintBoundary.toImage` 前执行，避免以压缩 PNG 大小代替原始位图内存
  限制。
- PNG 仍受 Rust FFI 的 16 MiB 输入上限约束；`ui.Image` 在 `finally` 中释放。
- 生产导出器主动请求并等待下一帧，随后重新取得 boundary；若仍需绘制即失败关闭，避免提交
  上一帧。测试以可替换的即时同步器隔离 Flutter 测试绑定的无帧环境。
- 新笔迹导致 revision 改变时，`OracleSessionController` 会在 exporter 返回后丢弃旧提交；
  exporter 本身不会记录或重放笔迹。

## 尚未接线

应用壳尚未创建生产 `OracleSessionController`、真实访问仓库或 native core，因此本轮不触发
任何上传。下一步应把同一个 `WritingCanvasExportBoundary` 同时注入 `WritingPage` 和
`CanvasPageSubmissionExporter` 的应用级 composition，并补 Flutter integration test；然后独立
推进 Rust FFI v2 回复笔画批读取。
