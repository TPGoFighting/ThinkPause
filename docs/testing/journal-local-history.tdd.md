# 本地日记库 TDD 证据

## 来源与用户旅程

本次实现由“将 Journal 从静态演示卡片改为真实、仅本机保存的日记库”需求推导。

- 用户完成一页书写并选择保存后，可以在日记库看到自己的真实条目。
- 用户可以按月/日查看和搜索仅存于本机的条目。
- 用户可以删除单条本地条目；删除前会得到不可恢复的提示。

## RED / GREEN

| 阶段 | 命令 | 结果 |
|---|---|---|
| RED | `./gradlew :app:testDebugUnitTest --tests com.riddle.diary.JournalEntryCodecTest` | 失败：`JournalEntry` 与 `JournalEntryCodec` 尚不存在。 |
| GREEN | `./gradlew :app:testDebugUnitTest --tests com.riddle.diary.JournalEntryCodecTest` | 通过。 |
| App 构建 | `./gradlew :app:assembleDebug` | 通过。 |

## 测试保证

| # | 保证 | 测试 | 类型 | 结果 |
|---|---|---|---|---|
| 1 | 中文手写预览与神谕回复经过编解码后保持一致 | `JournalEntryCodecTest.roundTripsChineseEntryWithoutLosingSensitiveText` | 单元 | PASS |
| 2 | 损坏的本地载荷会被拒绝，不返回半截历史 | `JournalEntryCodecTest.rejectsMalformedPayloadInsteadOfReturningPartialHistory` | 单元 | PASS |
| 3 | 条目会区分“有神谕回复”和“仅本地书写” | `JournalEntryCodecTest.entryExposesOracleReplyStateAndValidatesBoundedContent` | 单元 | PASS |
| 4 | 超过上限的预览在存储边界被拒绝 | `JournalEntryCodecTest.rejectsOversizedPreviewAtTheStorageBoundary` | 单元 | PASS |

## 已知范围

`JournalRepository` 使用 Android Keystore AES-GCM 和 `noBackupFilesDir`，需要在设备/模拟器上进行 Keystore 集成验证；本项目当前没有配置 JaCoCo，因此没有虚报 80% 覆盖率。书写页需在用户显式选择“保存到日记”时调用该仓库的保存 hook。
