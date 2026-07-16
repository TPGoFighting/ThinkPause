import 'dart:async';
import 'dart:collection';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:think_pause/core/ffi/core_event.dart';
import 'package:think_pause/core/ffi/think_pause_core.dart';
import 'package:think_pause/features/oracle/application/oracle_session_controller.dart';
import 'package:think_pause/features/oracle/domain/oracle_access.dart';
import 'package:think_pause/features/writing/application/writing_document_controller.dart';
import 'package:think_pause/features/writing/domain/ink_stroke.dart';

void main() {
  InkStroke strokeAt(double x) => InkStroke([
        InkPoint(position: Offset(x, 24), pressure: 0.8),
        InkPoint(position: Offset(x + 12, 36), pressure: 1.1),
      ]);

  CoreConfiguration configuration() => const CoreConfiguration(
        cloudEnabled: true,
        baseUrl: 'https://oracle.example.test',
        apiKey: 'test-key-not-a-real-secret',
        model: 'test-model',
        replyLanguage: 'zh-CN',
        replyLength: 'short',
      );

  group('OracleSessionController', () {
    test('does not export or submit a page before explicit consent', () async {
      final core = FakeThinkPauseCore();
      final exporter = FakePageSubmissionExporter();
      final access = FakeOracleAccessRepository(const OracleAccess.denied());
      final session = OracleSessionController(
        core: core,
        accessRepository: access,
        pageExporter: exporter,
      );
      addTearDown(session.dispose);
      session.document.addUserStroke(strokeAt(8));

      await session.retryCurrentDocument();

      expect(exporter.snapshots, isEmpty);
      expect(core.createdConfigurations, isEmpty);
      expect(core.configurations, isEmpty);
      expect(core.submissions, isEmpty);
      expect(session.document.oracleState, OracleState.idle);
    });

    test('submits exactly once after consent and starts the matching turn',
        () async {
      final core = FakeThinkPauseCore(turnIds: [7]);
      final exporter = FakePageSubmissionExporter();
      final session = OracleSessionController(
        core: core,
        accessRepository:
            FakeOracleAccessRepository(OracleAccess.granted(configuration())),
        pageExporter: exporter,
      );
      addTearDown(session.dispose);
      session.document.addUserStroke(strokeAt(8));

      await Future.wait([
        session.retryCurrentDocument(),
        session.retryCurrentDocument(),
      ]);

      expect(exporter.snapshots, hasLength(1));
      expect(core.createdConfigurations, hasLength(1));
      expect(core.configurations, isEmpty);
      expect(core.submissions, hasLength(1));
      expect(session.document.currentTurnId, 7);
      expect(session.document.oracleState, OracleState.thinking);
    });

    test('stops after export when consent was revoked during export', () async {
      final core = FakeThinkPauseCore();
      final exporter = BlockingPageSubmissionExporter();
      final access = FakeOracleAccessRepository(
        OracleAccess.granted(configuration(), version: 1),
      );
      final session = OracleSessionController(
        core: core,
        accessRepository: access,
        pageExporter: exporter,
      );
      addTearDown(session.dispose);
      session.document.addUserStroke(strokeAt(8));

      final pending = session.retryCurrentDocument();
      await exporter.started.future;
      access.access = const OracleAccess.denied(version: 2);
      exporter.complete();
      await pending;

      expect(core.createdConfigurations, isEmpty);
      expect(core.configurations, isEmpty);
      expect(core.submissions, isEmpty);
    });

    test('rechecks consent when a queued native create finally runs', () async {
      final delayedCreate = Completer<void>();
      final core = FakeThinkPauseCore(delayedCreate: delayedCreate);
      final access = FakeOracleAccessRepository(
        OracleAccess.granted(configuration(), version: 1),
      );
      final session = OracleSessionController(
        core: core,
        accessRepository: access,
        pageExporter: FakePageSubmissionExporter(),
      );
      addTearDown(session.dispose);
      session.document.addUserStroke(strokeAt(8));

      final pending = session.retryCurrentDocument();
      await core.createStarted.future;
      access.access = const OracleAccess.denied(version: 2);
      delayedCreate.complete();
      await pending;

      expect(core.submissions, isEmpty);
    });

    test('starts a consented turn from the document debounce callback',
        () async {
      final core = FakeThinkPauseCore(turnIds: [8]);
      final session = OracleSessionController(
        core: core,
        accessRepository:
            FakeOracleAccessRepository(OracleAccess.granted(configuration())),
        pageExporter: FakePageSubmissionExporter(),
        autoOracleDelay: Duration.zero,
      );
      addTearDown(session.dispose);

      session.document.addUserStroke(strokeAt(8));
      await Future<void>.delayed(Duration.zero);
      await Future<void>.delayed(Duration.zero);

      expect(core.submissions, hasLength(1));
      expect(session.document.currentTurnId, 8);
    });

    test('drops a stale export before configuring or submitting it', () async {
      final core = FakeThinkPauseCore();
      final exporter = BlockingPageSubmissionExporter();
      final session = OracleSessionController(
        core: core,
        accessRepository:
            FakeOracleAccessRepository(OracleAccess.granted(configuration())),
        pageExporter: exporter,
      );
      addTearDown(session.dispose);
      session.document.addUserStroke(strokeAt(8));

      final pending = session.retryCurrentDocument();
      await exporter.started.future;
      session.document.addUserStroke(strokeAt(32));
      exporter.complete();
      await pending;

      expect(core.configurations, isEmpty);
      expect(core.submissions, isEmpty);
      expect(session.document.currentTurnId, isNull);
    });

    test('cancels an active native turn once when new ink invalidates it',
        () async {
      final core = FakeThinkPauseCore(turnIds: [11]);
      final session = OracleSessionController(
        core: core,
        accessRepository:
            FakeOracleAccessRepository(OracleAccess.granted(configuration())),
        pageExporter: FakePageSubmissionExporter(),
      );
      addTearDown(session.dispose);
      session.document.addUserStroke(strokeAt(8));
      await session.retryCurrentDocument();

      session.document.addUserStroke(strokeAt(32));
      await Future<void>.delayed(Duration.zero);

      expect(core.cancelledTurnIds, [11]);
      expect(session.document.currentTurnId, isNull);
    });

    test('only accepts reply strokes for the current native turn', () async {
      final core = FakeThinkPauseCore(
        turnIds: [12],
        events: [
          const CoreEvent(
            turnId: 99,
            kind: CoreEventKind.replyStrokes,
            strokes: [
              ReplyStroke(
                width: 2,
                points: [ReplyPoint(x: 0.25, y: 0.5, pressure: 0.6)],
              ),
            ],
          ),
          const CoreEvent(
            turnId: 12,
            kind: CoreEventKind.replyStrokes,
            strokes: [
              ReplyStroke(
                width: 2,
                points: [ReplyPoint(x: 0.25, y: 0.5, pressure: 0.6)],
              ),
            ],
          ),
        ],
      );
      final session = OracleSessionController(
        core: core,
        accessRepository:
            FakeOracleAccessRepository(OracleAccess.granted(configuration())),
        pageExporter: FakePageSubmissionExporter(),
      );
      addTearDown(session.dispose);
      session.document.addUserStroke(strokeAt(8));
      await session.retryCurrentDocument();

      await session.pollOnce();
      await session.pollOnce();

      expect(session.document.replyStrokes, hasLength(1));
      expect(session.document.replyStrokes.single.points.single.position,
          const Offset(50, 100));
      expect(session.document.oracleState, OracleState.replying);
    });

    test('ignores a late terminal event from a cancelled older turn', () async {
      final core = FakeThinkPauseCore(
        turnIds: [13, 14],
        events: const [CoreEvent(turnId: 13, kind: CoreEventKind.failed)],
      );
      final session = OracleSessionController(
        core: core,
        accessRepository:
            FakeOracleAccessRepository(OracleAccess.granted(configuration())),
        pageExporter: FakePageSubmissionExporter(),
      );
      addTearDown(session.dispose);
      session.document.addUserStroke(strokeAt(8));
      await session.retryCurrentDocument();
      session.document.addUserStroke(strokeAt(32));
      await Future<void>.delayed(Duration.zero);
      await session.retryCurrentDocument();

      await session.pollOnce();

      expect(session.document.currentTurnId, 14);
      expect(session.document.oracleState, OracleState.thinking);
      expect(session.document.replyStrokes, isEmpty);
    });

    test('fails closed when submission fails without exposing an error body',
        () async {
      final core = FakeThinkPauseCore(submitError: StateError('upstream body'));
      final session = OracleSessionController(
        core: core,
        accessRepository:
            FakeOracleAccessRepository(OracleAccess.granted(configuration())),
        pageExporter: FakePageSubmissionExporter(),
      );
      addTearDown(session.dispose);
      session.document.addUserStroke(strokeAt(8));

      await session.retryCurrentDocument();

      expect(session.document.oracleState, OracleState.noResponse);
      expect(session.document.currentTurnId, isNull);
    });

    test('cancels a turn returned after access was invalidated', () async {
      final delayedTurn = Completer<int>();
      final core = FakeThinkPauseCore(delayedTurn: delayedTurn);
      final session = OracleSessionController(
        core: core,
        accessRepository:
            FakeOracleAccessRepository(OracleAccess.granted(configuration())),
        pageExporter: FakePageSubmissionExporter(),
      );
      addTearDown(session.dispose);
      session.document.addUserStroke(strokeAt(8));

      final pending = session.retryCurrentDocument();
      await core.submitStarted.future;
      await session.invalidateAccess();
      delayedTurn.complete(15);
      await pending;

      expect(core.cancelledTurnIds, [15]);
      expect(session.document.currentTurnId, isNull);
    });

    test('cancels an active turn when the same repository revokes access',
        () async {
      final core = FakeThinkPauseCore(turnIds: [16]);
      final access = FakeOracleAccessRepository(
        OracleAccess.granted(configuration(), version: 1),
      );
      final session = OracleSessionController(
        core: core,
        accessRepository: access,
        pageExporter: FakePageSubmissionExporter(),
      );
      addTearDown(session.dispose);
      session.document.addUserStroke(strokeAt(8));
      await session.retryCurrentDocument();
      access.access = const OracleAccess.denied(version: 2);

      await session.pollOnce();

      expect(core.cancelledTurnIds, [16]);
      expect(session.document.currentTurnId, isNull);
      expect(session.document.userStrokes, hasLength(1));
    });

    test('drops a poll event returned after the same repository revokes',
        () async {
      final delayedPoll = Completer<CoreEvent?>();
      final core = FakeThinkPauseCore(
        turnIds: [17],
        delayedPoll: delayedPoll,
      );
      final access = FakeOracleAccessRepository(
        OracleAccess.granted(configuration(), version: 1),
      );
      final session = OracleSessionController(
        core: core,
        accessRepository: access,
        pageExporter: FakePageSubmissionExporter(),
      );
      addTearDown(session.dispose);
      session.document.addUserStroke(strokeAt(8));
      await session.retryCurrentDocument();

      final polling = session.pollOnce();
      await core.pollStarted.future;
      access.access = const OracleAccess.denied(version: 2);
      delayedPoll.complete(
        const CoreEvent(
          turnId: 17,
          kind: CoreEventKind.replyStrokes,
          strokes: [
            ReplyStroke(
              width: 2,
              points: [ReplyPoint(x: 0.25, y: 0.5, pressure: 0.6)],
            ),
          ],
        ),
      );
      await polling;

      expect(core.cancelledTurnIds, [17]);
      expect(session.document.currentTurnId, isNull);
      expect(session.document.replyStrokes, isEmpty);
    });

    test('cancels immediately when the same repository emits replacement',
        () async {
      final core = FakeThinkPauseCore(turnIds: [18]);
      final access = ObservableOracleAccessRepository(
        OracleAccess.granted(configuration(), version: 1),
      );
      final session = OracleSessionController(
        core: core,
        accessRepository: access,
        pageExporter: FakePageSubmissionExporter(),
      );
      addTearDown(() async {
        await session.dispose();
        await access.dispose();
      });
      session.document.addUserStroke(strokeAt(8));
      await session.retryCurrentDocument();

      access.update(const OracleAccess.denied(version: 2));
      await Future<void>.delayed(Duration.zero);

      expect(core.cancelledTurnIds, [18]);
      expect(session.document.currentTurnId, isNull);
      expect(session.document.userStrokes, hasLength(1));
    });

    test('refuses a new revision after its access stream closes', () async {
      final core = FakeThinkPauseCore(turnIds: [19, 20]);
      final exporter = FakePageSubmissionExporter();
      final access = ObservableOracleAccessRepository(
        OracleAccess.granted(configuration(), version: 1),
      );
      final session = OracleSessionController(
        core: core,
        accessRepository: access,
        pageExporter: exporter,
      );
      addTearDown(() async {
        await session.dispose();
        await access.dispose();
      });
      session.document.addUserStroke(strokeAt(8));
      await session.retryCurrentDocument();
      await access.dispose();
      await Future<void>.delayed(Duration.zero);

      session.document.addUserStroke(strokeAt(32));
      await session.retryCurrentDocument();

      expect(core.cancelledTurnIds, [19]);
      expect(core.submissions, hasLength(1));
      expect(exporter.snapshots, hasLength(1));
    });

    test('disposes the core only after a late submission turn is cancelled',
        () async {
      final delayedTurn = Completer<int>();
      final core = FakeThinkPauseCore(delayedTurn: delayedTurn);
      final session = OracleSessionController(
        core: core,
        accessRepository:
            FakeOracleAccessRepository(OracleAccess.granted(configuration())),
        pageExporter: FakePageSubmissionExporter(),
      );
      session.document.addUserStroke(strokeAt(8));

      final submit = session.retryCurrentDocument();
      await core.submitStarted.future;
      final disposing = session.dispose();
      expect(core.disposed, isFalse);
      delayedTurn.complete(15);
      await Future.wait([submit, disposing]);

      expect(core.cancelledTurnIds, [15]);
      expect(core.disposed, isTrue);
    });
  });
}

class FakeOracleAccessRepository implements OracleAccessRepository {
  FakeOracleAccessRepository(this.access);

  OracleAccess access;
  final _changes = StreamController<OracleAccess>.broadcast();

  @override
  Stream<OracleAccess> get changes => _changes.stream;

  @override
  Future<OracleAccess> currentAccess() async => access;
}

class ObservableOracleAccessRepository extends FakeOracleAccessRepository {
  ObservableOracleAccessRepository(super.access);

  final _observableChanges = StreamController<OracleAccess>.broadcast();

  @override
  Stream<OracleAccess> get changes => _observableChanges.stream;

  void update(OracleAccess next) {
    access = next;
    _observableChanges.add(next);
  }

  Future<void> dispose() => _observableChanges.close();
}

class FakePageSubmissionExporter implements PageSubmissionExporter {
  final List<WritingDocumentSnapshot> snapshots = [];

  @override
  Future<PageSubmission> export(WritingDocumentSnapshot snapshot) async {
    snapshots.add(snapshot);
    return PageSubmission(
      pngBytes: Uint8List.fromList([1, 2, 3]),
      logicalWidth: 200,
      logicalHeight: 200,
    );
  }
}

class BlockingPageSubmissionExporter extends FakePageSubmissionExporter {
  final started = Completer<void>();
  final _submission = Completer<PageSubmission>();

  @override
  Future<PageSubmission> export(WritingDocumentSnapshot snapshot) {
    snapshots.add(snapshot);
    started.complete();
    return _submission.future;
  }

  void complete() {
    _submission.complete(PageSubmission(
      pngBytes: Uint8List.fromList([1, 2, 3]),
      logicalWidth: 200,
      logicalHeight: 200,
    ));
  }
}

class FakeThinkPauseCore implements ThinkPauseCore {
  FakeThinkPauseCore({
    List<int> turnIds = const [1],
    List<CoreEvent> events = const [],
    this.submitError,
    this.delayedTurn,
    this.delayedCreate,
    this.delayedPoll,
  })  : _turnIds = Queue<int>.of(turnIds),
        _events = Queue<CoreEvent>.of(events);

  final Queue<int> _turnIds;
  final Queue<CoreEvent> _events;
  final Object? submitError;
  final Completer<int>? delayedTurn;
  final Completer<void>? delayedCreate;
  final Completer<CoreEvent?>? delayedPoll;
  final submitStarted = Completer<void>();
  final createStarted = Completer<void>();
  final pollStarted = Completer<void>();
  final List<CoreConfiguration> createdConfigurations = [];
  final List<CoreConfiguration> configurations = [];
  final List<PageSubmission> submissions = [];
  final List<int> cancelledTurnIds = [];
  bool disposed = false;

  @override
  Future<void> cancel(int turnId) async {
    cancelledTurnIds.add(turnId);
  }

  @override
  Future<void> configure(CoreConfiguration configuration) async {
    configurations.add(configuration);
  }

  @override
  Future<void> create(CoreConfiguration configuration) async {
    createdConfigurations.add(configuration);
    if (!createStarted.isCompleted) createStarted.complete();
    if (delayedCreate != null) await delayedCreate!.future;
  }

  @override
  Future<void> dispose() async {
    disposed = true;
  }

  @override
  Future<CoreEvent?> pollEvent() async {
    if (!pollStarted.isCompleted) pollStarted.complete();
    if (delayedPoll != null) return delayedPoll!.future;
    return _events.isEmpty ? null : _events.removeFirst();
  }

  @override
  Future<int> submitPage(PageSubmission submission) async {
    if (submitError != null) throw submitError!;
    submissions.add(submission);
    if (!submitStarted.isCompleted) submitStarted.complete();
    if (delayedTurn != null) return delayedTurn!.future;
    return _turnIds.removeFirst();
  }
}
