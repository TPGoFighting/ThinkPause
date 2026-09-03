# Phase 3：Oracle 写作页本地装配检查点

**日期：** 2026-07-16

## 已交付

- 新增 `OracleWritingSession`，在一个受控组合体内创建同一个
  `WritingCanvasExportBoundary`、`CanvasPageSubmissionExporter`、
  `OracleSessionController` 与 `WritingDocumentController`。
- 新增 `OracleWritingPage` 作为薄页面宿主：它把组合体的 document 与 boundary 注入既有
  `WritingPage`，因此提交 PNG 的 boundary 与用户实际书写的 boundary 是同一个对象。
- 自动回合仍由 `WritingDocumentController` 的防抖触发；提交前由 `OracleSessionController`
  查询 `OracleAccessRepository`。未获明确同意时不会导出 PNG、创建/配置 core 或提交页面。
- 宿主仅在存在活动 turn 时轮询，并抑制重叠轮询；卸载时先停止定时器，再释放会话。释放会
  取消活动 turn、等待在途操作并最终释放 core。
- 替换访问仓库或时序参数不会重建 document 或销毁同一 core：宿主通过受控代理切换访问仓库，
  保留本地笔迹；访问变化会取消活动 turn。只有 core identity 变化时才释放旧会话并 fail-closed
  等待清理后创建新会话。
- `invalidateAccess()` 会推进访问代际。即使 native `submitPage` 已开始、尚未返回 turn ID，
  返回后也会复核代际和当前访问并立即取消失效 turn，绝不将其设为活动回合。
- 每个活动 turn 都记录授权版本；轮询在读取 native event 前及返回后都会复读 access。若拒绝、
  版本变化或读取失败则取消 turn、清除未完成回复并保留用户笔迹，不会追加在途轮询的旧回复。

## 明确未接入的生产能力

- `ThinkPauseApp` 仍保留纯本地 `WritingPage`，没有构造真实 `ThinkPauseCore`、访问仓库、
  服务地址、令牌或 API Key；本阶段不会触发网络或 FFI 上传。
- 真实授权/设置、可观察的授权撤回通知、Rust FFI v2 回复笔画读取、代理、日记库和安全存储
  仍未实现。当前父级替换访问仓库时会立即取消活动 turn；同一仓库实例的内部撤回会在下一次
  轮询前按版本失效。设置页仍应提供主动通知，以避免等待一个轮询周期。

## TDD 与验证范围

- RED：`OracleWritingPage` 尚不存在时，页面装配测试因 import/类型缺失失败。
- GREEN：本地 fake core 验证自动防抖提交的共享 boundary、未授权时零 core 调用、授权仓库
  从允许替换为拒绝后保留笔迹且零提交、同 core 的允许替换仍可提交、撤回时取消活动 turn，
  以及卸载后的取消、释放和停止轮询。
- 所有测试只使用占位配置和内存 PNG；不写文件、不记录用户笔迹、不连接真实服务。
- 最终验证：`flutter analyze --no-fatal-infos` 通过；`flutter test --coverage` 45 项通过，
  行覆盖率 598/677（88.33%）。

## 后续建议

1. 将可撤回的授权/配置变化建模为通知边界，向 `OracleSessionController` 提供显式
   `invalidateAccess()`，并先用测试固定取消和旧事件隔离语义。
2. 设计并实现 Rust FFI v2 的受限回复笔画批读取，再以本地 fake/fixture 验证逐笔回信。
3. 只有在上述边界完成后，才将安全存储的访问仓库和 FFI core 注入应用壳；真实网络仍需保持
   opt-in。
