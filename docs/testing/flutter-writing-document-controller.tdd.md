# Flutter WritingDocumentController — TDD Evidence

**日期：** 2026-07-16

**关联计划：** [Flutter 神谕完整界面计划](../migration/flutter-oracle-complete-ui-plan.md)

## 范围

本轮实现 `WritingDocumentController` 的纯本地文档状态边界，并将
`WritingCanvas`/`WritingPage` 接到该边界：用户笔迹、回复笔迹、橡皮状态、撤销、
清空确认、归档去重、2 秒自动回合意图，以及以 revision/turn ID 隔离过期事件。

控制器不处理指针采样、PNG 导出、Rust FFI、网络、同意、凭据或持久化。自动计时到期
只产生不可变的用户笔迹快照；未来协调器负责导出和提交该快照。

## 环境恢复

本机原先没有 `flutter`/`dart`。使用 Flutter stable 3.44.6（Dart 3.12.2）的临时
SDK 完成 `flutter doctor`、`flutter pub get` 和测试。SDK 位于临时目录，不作为项目
依赖或提交内容。

首次分析还发现未编译的 Dart FFI 绑定问题：C 结构体字段必须经 `Pointer.ref` 访问，
且 `_checkStatus` 使用了无效的 switch 分支语法。已做 ABI 等价修复；不改变 native
接口、请求内容或敏感数据边界。

## RED / GREEN 证据

| 阶段 | 命令 | 结果 |
|---|---|---|
| RED | `flutter test test/features/writing/application/writing_document_controller_test.dart` | 失败：`writing_document_controller.dart` 与其公开类型不存在。 |
| GREEN | 同一命令 | 10 项控制器测试通过。 |
| Canvas RED | `flutter test test/features/writing/presentation/writing_canvas_test.dart` | 失败：Canvas 尚未暴露控制器所有的笔迹和输入回调。 |
| Canvas GREEN | 同一命令 | 4 项 Widget 测试通过，包含多指隔离和长笔划中段擦除。 |
| Page RED | `flutter test test/features/writing/presentation/writing_page_test.dart` | 失败：页面仍使用旧 Canvas API，且不能注入控制器。 |
| Page GREEN | 同一命令 | 3 项 Widget 测试通过，包含替换注入控制器。 |
| 静态分析 | `flutter analyze` | 通过，无问题。 |
| 全量测试 | `flutter test --coverage` | 通过，18 项测试。 |
| 覆盖率 | `flutter test --coverage` | 276/304 行，90.79%。 |

## 受保护的行为

- 最后一次用户笔迹或擦除后 2 秒才产生一次本地自动回合意图。
- 新笔迹、撤销、擦除和确认清空都会递增 revision，清除回复笔迹，并使活动回合失效。
- 过期 revision 无法开始回合；旧回合的回复、完成和失败事件不能影响新回合。
- 只有非空的用户笔迹 revision 可以归档，且每个 revision 仅能归档一次。
- 快照只含不可变的用户笔迹，不含神谕回复；释放控制器会取消尚未到期的计时器。
- 销毁拥有活动回合的控制器会通知协调器取消该 turn；未来 FFI 接入必须把此通知映射为
  native `cancel`，防止页面销毁后旧回合继续返回数据。
- Canvas 仅暂存正在输入的笔迹；完成时把笔迹交给控制器，橡皮只回报命中的用户笔迹
  索引，不会擦除回复笔迹。
- Canvas 锁定第一根活跃指针，忽略第二根手指或掌触；橡皮按点到线段的最短距离命中，
  快速书写的长笔划中段也可擦除。
- 写作页只显示“神谕思考中 / 神谕在回信 / 神谕暂时无回应”三种非空状态；所有操作
  控件均带可见中文文字，清空必须经可见确认对话框。
- 页面可安全地替换外部注入的控制器；尚未实现导航的“日记库”和“设置”保持可见但
  禁用，避免向用户展示无动作的可点控件。

## 协调器约束

`onAutoOracleDue` 之后、`beginTurn` 之前，用户仍可能继续书写。未来的
`OracleSessionController` 必须在 `beginTurn` 返回 `false` 时取消或丢弃旧请求，
绝不能把旧请求的结果绘制到新 revision。

## 下一步

在此本地 UI 边界之后，再接入 PNG 导出及 Rust FFI。协调器和 FFI 集成测试必须继续
使用本地 HTTPS/SSE fixture，不得使用真实手写页、真实模型密钥或外部模型服务。
