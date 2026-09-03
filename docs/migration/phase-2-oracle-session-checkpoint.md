# Phase 2：Oracle 会话协调器检查点

**日期：** 2026-07-16

**提交：** `5d33e4c feat: coordinate consented oracle sessions`

**草稿 PR：** <https://github.com/TPGoFighting/ThinkPause/pull/1>

## 已完成

- 新增 `OracleSessionController`，由它创建并拥有单页
  `WritingDocumentController`，接收两秒防抖后的不可变用户笔迹快照。
- 新增 `OracleAccessRepository` 与 `OracleAccess`：未取得明确同意时，不导出 PNG、
  不初始化/配置 native core、也不提交页面。
- 新增 `PageSubmissionExporter` 边界。它目前仅有 fake；真实实现必须从画布专属
  `RepaintBoundary` 导出，不能包含工具栏、状态文案或其他页面内容。
- 修正 FFI 事件语义：`CoreEvent.turnId` 明确是 native turn ID，旧回合事件不会影响当前
  revision；保留废弃的 `sequence` 读取别名以兼容已有调用方。
- 将 native `create/configure/submit/poll/cancel/dispose` 串行化。新笔迹、清空、擦除、
  撤销和释放页面均会取消活动 turn；释放会等待在途提交和取消结束后再销毁 handle。
- 在导出后、初始化/配置实际执行时、以及 `submitPage` 实际执行时均重新读取授权版本。
  因此在异步或 native 队列等待期间撤回同意，不会继续上传页面。

## TDD 与验证

- RED：新增 Oracle 会话测试时，协调器、同意边界和 `turnId` API 均不存在，测试编译失败。
- GREEN：Oracle 专项 11 项测试通过，覆盖未同意、重入、防抖、revision 竞争、撤回授权、
  取消、旧事件、失败和 dispose 竞态。
- Flutter：`flutter analyze --no-fatal-infos` 通过；`flutter test --coverage` 共 29 项通过，
  行覆盖率 87.63%。
- Android：安装 OpenJDK 17 后，`./gradlew :app:testDebugUnitTest` 通过。
- `riddle_core_ffi.dart` 暂时排除 Flutter 覆盖率：该动态库适配器由 Rust FFI 测试覆盖，
  Flutter 尚无 Android native fixture。接入真机集成测试后必须移除此豁免。

## 严格边界

- 不存在默认上传、真实 API Key、真实手写页或外部模型调用。
- 当前 Rust ABI v1 没有回复笔画批读取；`textDelta` 不会显示或持久化，不能宣称已经
  完成端到端手写回信。
- `OracleAccessRepository` 的生产实现必须在同意、服务地址或凭据变更时递增 `version`，
  并由设置/引导 UI 主动触发当前会话的取消或重新授权。

## 后续主线

已完成画布专属 PNG exporter：它用受控的 `WritingCanvasExportBoundary` 只包裹用户墨迹层，
并在内存中返回 PNG 和逻辑宽高。详情见
[画布 PNG 导出器 TDD](../testing/flutter-canvas-page-submission-exporter.tdd.md)。下一步是应用级
composition：让 `WritingPage` 和 exporter 共享同一 boundary，再在本地 fixture 下接入会话；
真实 FFI v2 回复笔画批读取仍须作为独立的 Rust/Dart 小步推进。
