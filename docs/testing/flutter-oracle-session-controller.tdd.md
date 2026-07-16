# Flutter OracleSessionController — TDD Evidence

**日期：** 2026-07-16

**关联计划：** [Flutter 神谕完整界面计划](../migration/flutter-oracle-complete-ui-plan.md)

## 范围

本轮新增纯 Dart 的 `OracleSessionController`，将本地
`WritingDocumentController` 的自动回合意图连接到可替换的三项边界：

- `OracleAccessRepository`：提供本次明确同意和仅内存中的 FFI 配置；
- `PageSubmissionExporter`：未来由仅包含画布的 `RepaintBoundary` 适配；
- `ThinkPauseCore`：通过 fake 验证原生提交、取消和轮询协议。

控制器不提供默认模型服务、不持久化配置或 PNG、不记录笔迹/请求内容，也不会在未同意
前导出 PNG、配置 native core 或提交页面。

## RED / GREEN 证据

| 阶段 | 命令 | 结果 |
|---|---|---|
| RED | `flutter test test/features/oracle/application/oracle_session_controller_test.dart` | 失败：协调器、访问边界和 `CoreEvent.turnId` 尚不存在。 |
| GREEN | 同一命令 | 11 项协调器测试通过。 |
| 静态分析 | `flutter analyze --no-fatal-infos` | 通过，无问题。 |
| Flutter 全量测试 | `flutter test --coverage` | 29 项测试通过。 |
| Flutter 覆盖率 | `coverage/lcov.info` | 418/477 行，87.63%。 |
| Android 单测 | `JAVA_HOME="$(brew --prefix openjdk@17)/libexec/openjdk.jdk/Contents/Home" ./gradlew :app:testDebugUnitTest` | 通过。 |

## 受保护的行为

- 同意未授予时，自动或显式重试均不会导出、配置或提交页面。
- PNG 导出或 native 配置期间若同意被撤回（或配置版本变化），在提交前会重新核验并停止。
- 同一 revision 的并发触发只会提交一次；导出期间有新笔迹时，旧快照不会配置或提交。
- 原生提交成功但无法开始匹配 revision 的回合时，会取消刚返回的 native turn。
- 新笔迹、擦除、撤销、清空或释放页面使活动 turn 失效时，协调器只向 native core 取消一次。
- 所有 native create/configure/submit/poll/cancel/destroy 调用经单一队列执行；释放会等待在途
  提交和取消完成，避免已销毁 handle 上的迟到取消。
- `CoreEvent` 现在明确以 `turnId` 标识来源；旧 turn 的回复、完成和失败事件不会污染当前页。
- 回复笔画坐标在宿主提交时记录的逻辑尺寸内映射；来自 Rust 的文本增量不会显示或持久化。
- 导出/提交失败只显示既有的通用“神谕暂时无回应”状态，不暴露上游错误正文。

## 覆盖率边界

`riddle_core_ffi.dart` 标记为 `coverage:ignore-file`。它是动态库 ABI 适配器，当前 Flutter
单元测试不加载 Android native library；该层由 Rust FFI 测试覆盖。宿主侧协议、同意门控、
revision/turn 隔离和错误路径均由 Flutter fake 测试覆盖。接入真实 Android 动态库后，应补充
device/integration fixture 并移除此豁免。

## 尚未实现

- 画布 `RepaintBoundary` 的真实 PNG 导出和 UI 接线；
- Rust FFI v2 的回复笔画批读取接口。当前 v1 不会解码 `replyStrokes`，因此本轮不能宣称
  已交付端到端手写回信；
- 首次授权、默认代理、SecureVault、日记库和设置页。

下一小步应先完成画布专属 PNG exporter 的 Widget/集成 RED 测试，再将它注入本协调器；
仍不得使用真实手写内容、真实 API Key 或外部模型服务。
