import 'dart:async';
import 'dart:typed_data';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:think_pause/core/ffi/core_event.dart';
import 'package:think_pause/core/ffi/think_pause_core.dart';
import 'package:think_pause/features/oracle/application/oracle_writing_session.dart';
import 'package:think_pause/features/oracle/domain/oracle_access.dart';
import 'package:think_pause/features/writing/domain/ink_stroke.dart';
import 'package:think_pause/features/writing/presentation/writing_page.dart';

void main() {
  InkStroke stroke() => InkStroke([
        const InkPoint(position: Offset(16, 20), pressure: 1),
        const InkPoint(position: Offset(44, 48), pressure: 1),
      ]);

  testWidgets('does not export or initialize the core without consent',
      (tester) async {
    final core = FakeThinkPauseCore();
    final session = OracleWritingSession(
      core: core,
      accessRepository: FakeOracleAccessRepository(const OracleAccess.denied()),
      autoOracleDelay: const Duration(days: 1),
    );
    await tester.pumpWidget(
      MaterialApp(
        home: WritingPage(
          controller: session.document,
          canvasExportBoundary: session.canvasExportBoundary,
        ),
      ),
    );
    session.document.addUserStroke(stroke());
    await tester.pump();

    await session.retryCurrentDocument();

    expect(core.createdConfigurations, isEmpty);
    expect(core.submissions, isEmpty);
    await session.dispose();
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

class FakeThinkPauseCore implements ThinkPauseCore {
  final List<CoreConfiguration> createdConfigurations = [];
  final List<PageSubmission> submissions = [];

  @override
  Future<void> cancel(int turnId) async {}

  @override
  Future<void> configure(CoreConfiguration configuration) async {}

  @override
  Future<void> create(CoreConfiguration configuration) async {
    createdConfigurations.add(configuration);
  }

  @override
  Future<void> dispose() async {}

  @override
  Future<CoreEvent?> pollEvent() async => null;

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
