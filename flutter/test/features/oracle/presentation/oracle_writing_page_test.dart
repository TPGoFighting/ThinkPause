import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:think_pause/core/ffi/core_event.dart';
import 'package:think_pause/core/ffi/think_pause_core.dart';
import 'package:think_pause/features/oracle/domain/oracle_access.dart';
import 'package:think_pause/features/oracle/presentation/oracle_writing_page.dart';
import 'package:think_pause/features/writing/domain/ink_stroke.dart';
import 'package:think_pause/features/writing/presentation/writing_page.dart';

void main() {
  const configuration = CoreConfiguration(
    cloudEnabled: true,
    baseUrl: 'https://oracle.example.test',
    apiKey: 'test-key-not-a-real-secret',
    model: 'test-model',
    replyLanguage: 'zh-CN',
    replyLength: 'short',
  );

  InkStroke stroke() => InkStroke([
        const InkPoint(position: Offset(16, 20), pressure: 1),
        const InkPoint(position: Offset(44, 48), pressure: 1),
      ]);

  testWidgets('owns one boundary through automatic consented submission',
      (tester) async {
    final core = FakeThinkPauseCore();
    await tester.pumpWidget(
      MaterialApp(
        home: OracleWritingPage(
          core: core,
          accessRepository: FakeOracleAccessRepository(
            const OracleAccess.granted(configuration),
          ),
          autoOracleDelay: const Duration(milliseconds: 1),
          pollingInterval: const Duration(days: 1),
        ),
      ),
    );
    final page = tester.widget<WritingPage>(find.byType(WritingPage));
    page.controller!.addUserStroke(stroke());
    await tester.pump(const Duration(milliseconds: 1));
    await tester.pump();

    await tester.runAsync(() async {
      await Future<void>.delayed(const Duration(milliseconds: 50));
    });
    await tester.pump();

    expect(find.byKey(const ValueKey('user-ink-layer')), findsOneWidget);
    expect(core.createdConfigurations, hasLength(1));
    expect(core.submissions, hasLength(1));
  });

  testWidgets('stops local polling and disposes the owned session on unmount',
      (tester) async {
    final core = FakeThinkPauseCore();
    await tester.pumpWidget(
      MaterialApp(
        home: OracleWritingPage(
          core: core,
          accessRepository: FakeOracleAccessRepository(
            const OracleAccess.granted(configuration),
          ),
          autoOracleDelay: const Duration(milliseconds: 1),
          pollingInterval: const Duration(milliseconds: 1),
        ),
      ),
    );
    final page = tester.widget<WritingPage>(find.byType(WritingPage));
    page.controller!.addUserStroke(stroke());
    await tester.pump(const Duration(milliseconds: 1));
    await tester.pump();
    await tester.runAsync(() async {
      await Future<void>.delayed(const Duration(milliseconds: 50));
    });
    await tester.pump();

    await tester.pump(const Duration(milliseconds: 10));
    expect(core.pollCalls, greaterThan(0));

    await tester.pumpWidget(const SizedBox.shrink());
    await tester.runAsync(() async {
      await Future<void>.delayed(const Duration(milliseconds: 50));
    });

    expect(core.cancelledTurnIds, [1]);
    expect(core.disposeCalls, 1);
    final pollsAfterUnmount = core.pollCalls;
    await tester.pump(const Duration(milliseconds: 10));
    expect(core.pollCalls, pollsAfterUnmount);
  });

  testWidgets('keeps local ink when a granted repository becomes denied',
      (tester) async {
    final core = FakeThinkPauseCore();
    final granted = FakeOracleAccessRepository(
      const OracleAccess.granted(configuration),
    );
    await tester.pumpWidget(
      MaterialApp(
        home: OracleWritingPage(
          core: core,
          accessRepository: granted,
          autoOracleDelay: const Duration(days: 1),
          pollingInterval: const Duration(days: 1),
        ),
      ),
    );
    final original = tester.widget<WritingPage>(find.byType(WritingPage));
    original.controller!.addUserStroke(stroke());

    await tester.pumpWidget(
      MaterialApp(
        home: OracleWritingPage(
          core: core,
          accessRepository: FakeOracleAccessRepository(
            const OracleAccess.denied(),
          ),
          autoOracleDelay: const Duration(milliseconds: 1),
          pollingInterval: const Duration(days: 1),
        ),
      ),
    );
    final updated = tester.widget<WritingPage>(find.byType(WritingPage));
    expect(updated.controller, same(original.controller));
    expect(updated.controller!.userStrokes, hasLength(1));
    await tester.pump(const Duration(milliseconds: 1));
    await tester.pump();
    await tester.runAsync(() async {
      await Future<void>.delayed(const Duration(milliseconds: 50));
    });

    expect(core.createdConfigurations, isEmpty);
    expect(core.submissions, isEmpty);
  });

  testWidgets('reuses the core when a granted repository is replaced',
      (tester) async {
    final core = FakeThinkPauseCore();
    await tester.pumpWidget(
      MaterialApp(
        home: OracleWritingPage(
          core: core,
          accessRepository: FakeOracleAccessRepository(
            const OracleAccess.granted(configuration),
          ),
          autoOracleDelay: const Duration(days: 1),
          pollingInterval: const Duration(days: 1),
        ),
      ),
    );
    final original = tester.widget<WritingPage>(find.byType(WritingPage));
    original.controller!.addUserStroke(stroke());

    await tester.pumpWidget(
      MaterialApp(
        home: OracleWritingPage(
          core: core,
          accessRepository: FakeOracleAccessRepository(
            const OracleAccess.granted(configuration),
          ),
          autoOracleDelay: const Duration(milliseconds: 1),
          pollingInterval: const Duration(days: 1),
        ),
      ),
    );
    final updated = tester.widget<WritingPage>(find.byType(WritingPage));
    expect(updated.controller, same(original.controller));
    updated.controller!.addUserStroke(stroke());
    await tester.pump(const Duration(milliseconds: 1));
    await tester.pump();
    await tester.runAsync(() async {
      await Future<void>.delayed(const Duration(milliseconds: 50));
    });
    await tester.pump();

    expect(core.createdConfigurations, hasLength(1));
    expect(core.submissions, hasLength(1));
    expect(core.disposeCalls, 0);
  });

  testWidgets('cancels an active turn when a repository becomes denied',
      (tester) async {
    final core = FakeThinkPauseCore();
    await tester.pumpWidget(
      MaterialApp(
        home: OracleWritingPage(
          core: core,
          accessRepository: FakeOracleAccessRepository(
            const OracleAccess.granted(configuration),
          ),
          autoOracleDelay: const Duration(milliseconds: 1),
          pollingInterval: const Duration(days: 1),
        ),
      ),
    );
    final page = tester.widget<WritingPage>(find.byType(WritingPage));
    page.controller!.addUserStroke(stroke());
    await tester.pump(const Duration(milliseconds: 1));
    await tester.pump();
    await tester.runAsync(() async {
      await Future<void>.delayed(const Duration(milliseconds: 50));
    });
    await tester.pump();
    expect(page.controller!.currentTurnId, 1);

    await tester.pumpWidget(
      MaterialApp(
        home: OracleWritingPage(
          core: core,
          accessRepository: FakeOracleAccessRepository(
            const OracleAccess.denied(),
          ),
          autoOracleDelay: const Duration(milliseconds: 1),
          pollingInterval: const Duration(days: 1),
        ),
      ),
    );
    await tester.pump();

    expect(core.cancelledTurnIds, [1]);
    expect(page.controller!.currentTurnId, isNull);
    expect(page.controller!.userStrokes, hasLength(1));
  });

  testWidgets('cancels immediately when the same repository emits revocation',
      (tester) async {
    final core = FakeThinkPauseCore();
    final access = ObservableOracleAccessRepository(
      const OracleAccess.granted(configuration, version: 1),
    );
    addTearDown(access.dispose);
    await tester.pumpWidget(
      MaterialApp(
        home: OracleWritingPage(
          core: core,
          accessRepository: access,
          autoOracleDelay: const Duration(milliseconds: 1),
          pollingInterval: const Duration(days: 1),
        ),
      ),
    );
    final page = tester.widget<WritingPage>(find.byType(WritingPage));
    page.controller!.addUserStroke(stroke());
    await tester.pump(const Duration(milliseconds: 1));
    await tester.pump();
    await tester.runAsync(() async {
      await Future<void>.delayed(const Duration(milliseconds: 50));
    });
    await tester.pump();
    expect(page.controller!.currentTurnId, 1);

    access.update(const OracleAccess.denied(version: 2));
    await tester.pump();

    expect(core.cancelledTurnIds, [1]);
    expect(page.controller!.currentTurnId, isNull);
    expect(page.controller!.userStrokes, hasLength(1));
  });

  testWidgets('fails closed when the same repository stream closes',
      (tester) async {
    final core = FakeThinkPauseCore();
    final access = ObservableOracleAccessRepository(
      const OracleAccess.granted(configuration, version: 1),
    );
    await tester.pumpWidget(
      MaterialApp(
        home: OracleWritingPage(
          core: core,
          accessRepository: access,
          autoOracleDelay: const Duration(milliseconds: 1),
          pollingInterval: const Duration(days: 1),
        ),
      ),
    );
    final page = tester.widget<WritingPage>(find.byType(WritingPage));
    page.controller!.addUserStroke(stroke());
    await tester.pump(const Duration(milliseconds: 1));
    await tester.pump();
    await tester.runAsync(() async {
      await Future<void>.delayed(const Duration(milliseconds: 50));
    });
    await tester.pump();

    await access.dispose();
    await tester.pump();

    expect(core.cancelledTurnIds, [1]);
    expect(page.controller!.currentTurnId, isNull);
    expect(page.controller!.userStrokes, hasLength(1));
  });

  testWidgets('rebinds observable access events after repository replacement',
      (tester) async {
    final core = FakeThinkPauseCore();
    final oldAccess = ObservableOracleAccessRepository(
      const OracleAccess.granted(configuration, version: 1),
    );
    final newAccess = ObservableOracleAccessRepository(
      const OracleAccess.granted(configuration, version: 2),
    );
    addTearDown(oldAccess.dispose);
    addTearDown(newAccess.dispose);
    await tester.pumpWidget(
      MaterialApp(
        home: OracleWritingPage(
          core: core,
          accessRepository: oldAccess,
          autoOracleDelay: const Duration(milliseconds: 1),
          pollingInterval: const Duration(days: 1),
        ),
      ),
    );
    final page = tester.widget<WritingPage>(find.byType(WritingPage));
    page.controller!.addUserStroke(stroke());
    await tester.pump(const Duration(milliseconds: 1));
    await tester.pump();
    await tester.runAsync(() async {
      await Future<void>.delayed(const Duration(milliseconds: 50));
    });
    await tester.pump();

    await tester.pumpWidget(
      MaterialApp(
        home: OracleWritingPage(
          core: core,
          accessRepository: newAccess,
          autoOracleDelay: const Duration(milliseconds: 1),
          pollingInterval: const Duration(days: 1),
        ),
      ),
    );
    await tester.pump();
    expect(core.cancelledTurnIds, [1]);

    page.controller!.addUserStroke(stroke());
    await tester.pump(const Duration(milliseconds: 1));
    await tester.pump();
    await tester.runAsync(() async {
      await Future<void>.delayed(const Duration(milliseconds: 50));
    });
    await tester.pump();
    expect(page.controller!.currentTurnId, 1);

    oldAccess.update(const OracleAccess.denied(version: 3));
    await tester.pump();
    expect(core.cancelledTurnIds, [1]);

    newAccess.update(const OracleAccess.denied(version: 3));
    await tester.pump();
    expect(core.cancelledTurnIds, [1, 1]);
  });
}

class FakeOracleAccessRepository implements OracleAccessRepository {
  FakeOracleAccessRepository(this.access);

  final OracleAccess access;
  final _changes = StreamController<OracleAccess>.broadcast();

  @override
  Stream<OracleAccess> get changes => _changes.stream;

  @override
  Future<OracleAccess> currentAccess() async => access;
}

class ObservableOracleAccessRepository implements OracleAccessRepository {
  ObservableOracleAccessRepository(this.access);

  OracleAccess access;
  final _changes = StreamController<OracleAccess>.broadcast();

  @override
  Stream<OracleAccess> get changes => _changes.stream;

  @override
  Future<OracleAccess> currentAccess() async => access;

  void update(OracleAccess next) {
    access = next;
    _changes.add(next);
  }

  Future<void> dispose() => _changes.close();
}

class FakeThinkPauseCore implements ThinkPauseCore {
  final List<CoreConfiguration> createdConfigurations = [];
  final List<PageSubmission> submissions = [];
  final List<int> cancelledTurnIds = [];
  int disposeCalls = 0;
  int pollCalls = 0;

  @override
  Future<void> cancel(int turnId) async => cancelledTurnIds.add(turnId);

  @override
  Future<void> configure(CoreConfiguration configuration) async {}

  @override
  Future<void> create(CoreConfiguration configuration) async {
    createdConfigurations.add(configuration);
  }

  @override
  Future<void> dispose() async => disposeCalls++;

  @override
  Future<CoreEvent?> pollEvent() async {
    pollCalls++;
    return null;
  }

  @override
  Future<int> submitPage(PageSubmission submission) async {
    submissions.add(
      PageSubmission(
        pngBytes: Uint8List.fromList(submission.pngBytes),
        logicalWidth: submission.logicalWidth,
        logicalHeight: submission.logicalHeight,
      ),
    );
    return 1;
  }
}
