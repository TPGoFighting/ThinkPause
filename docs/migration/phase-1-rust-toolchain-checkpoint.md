# Phase 1 Rust 工具链恢复与验证检查点

**日期：** 2026-07-16

**范围：** 本地 Rust 开发工具链、Phase 1 HTTPS/SSE 工作器回归验证，以及聚焦的 Git
检查点；不包含 Flutter 草稿、Android 源码或其他工作区改动。

## 已完成

已为活动 Rust 工具链安装以下组件：

- `rustfmt`
- `clippy`
- `llvm-tools-preview`
- `cargo-llvm-cov`（Cargo 子命令）

工具安装发生在用户级 Rust/Cargo 环境，不改变项目依赖接口。项目为了本地 HTTPS
fixture 新增的测试依赖仍由 `riddle-core/Cargo.toml` 和 `Cargo.lock` 固化。

## 验证结果

| 检查 | 结果 |
|---|---|
| `rustfmt --check src/oracle.rs src/ffi.rs` | 通过。仅检查本阶段改动文件，未重排既有的全仓格式差异。 |
| `cargo clippy -- -D warnings` | 原始严格模式报告既有模块和既有 Oracle 结构中的 6 类告警；在这些明确基线豁免后，其余告警为零。 |
| `cargo test` | 46 项通过（38 单元 + 8 C ABI 集成）。 |
| `cargo test --features android-jni` | 47 项通过（39 单元 + 8 C ABI 集成）。 |
| `cargo build --release` | 通过。 |
| `cargo llvm-cov --fail-under-lines 80` | 未通过：全仓行覆盖率为 62.13%。 |

覆盖率不是假阳性：未覆盖量主要来自未触碰且缺少测试的 `diary.rs`、`guide.rs` 和
`frame.rs` 等 UI/绘制路径。此次没有为了通过阈值而修改这些无关模块。后续若把
80% 作为仓库门槛，应单独立项补齐这些路径的测试，或经团队明确同意后设定分层、
按目录执行的覆盖率门槛。

## Git 检查点

已恢复 `.git` 暂存区与提交写入权限，并创建：

`f95e70d test: verify local HTTPS SSE worker`

该提交仅包含：

- `riddle-core` 的 HTTPS/SSE fixture、流式截断与取消边界修复，以及锁定依赖；
- Phase 1 流式工作器、TDD 证据和完成记录文档。

明确未包含：`.gitignore`、`flutter/pubspec.yaml`、`flutter/test/`、既有 Android
源码/测试、迁移计划和其他未跟踪文档。

## 可续接操作

1. 安装 Flutter/Dart SDK，先执行 `flutter doctor`、`flutter pub get` 与现有测试；
   不把当前未验证的 Flutter 草稿并入 Rust checkpoint。
2. 以 `WritingDocumentController` 的 2 秒防抖、回合失效和笔迹编辑规则写 RED 测试，
   再实现纯本地状态控制器。
3. 在控制器稳定后，再接入 PNG 导出与 Rust FFI；真实网络或模型密钥仍不进入测试。
4. 单独规划覆盖率提升工作，优先为 `diary.rs` 的状态机和 `frame.rs`/`guide.rs` 的
   可测试逻辑补测试，直到满足已定的 80% 门槛。
