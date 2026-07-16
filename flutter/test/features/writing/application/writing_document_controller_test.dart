import 'package:fake_async/fake_async.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:think_pause/features/writing/application/writing_document_controller.dart';
import 'package:think_pause/features/writing/domain/ink_stroke.dart';

void main() {
  InkStroke strokeAt(double x) => InkStroke([
        InkPoint(position: Offset(x, 24), pressure: 0.8),
        InkPoint(position: Offset(x + 12, 36), pressure: 1.1),
      ]);

  group('WritingDocumentController', () {
    test('starts empty and only archives a non-empty revision once', () {
      final controller = WritingDocumentController();
      addTearDown(controller.dispose);

      expect(controller.userStrokes, isEmpty);
      expect(controller.canUndo, isFalse);
      expect(controller.markArchived(), isFalse);

      controller.addUserStroke(strokeAt(8));

      expect(controller.markArchived(), isTrue);
      expect(controller.markArchived(), isFalse);
      expect(controller.archiveState, ArchiveState.archived);
    });

    test('debounces a local auto-oracle intent after the last user change', () {
      fakeAsync((async) {
        final dueSnapshots = <WritingDocumentSnapshot>[];
        final controller = WritingDocumentController(
          autoOracleDelay: const Duration(seconds: 2),
          onAutoOracleDue: dueSnapshots.add,
        );
        addTearDown(controller.dispose);

        controller.addUserStroke(strokeAt(8));
        async.elapse(const Duration(seconds: 1));
        controller.addUserStroke(strokeAt(32));
        async.elapse(const Duration(seconds: 1));
        expect(dueSnapshots, isEmpty);

        async.elapse(const Duration(seconds: 1));
        expect(dueSnapshots, hasLength(1));
        expect(dueSnapshots.single.userStrokes, hasLength(2));
        expect(dueSnapshots.single.revision, controller.revision);
      });
    });

    test('new handwriting invalidates the active turn and removes reply ink',
        () {
      final invalidatedTurns = <int>[];
      final controller = WritingDocumentController(
        onTurnInvalidated: invalidatedTurns.add,
      );
      addTearDown(controller.dispose);
      controller.addUserStroke(strokeAt(8));
      final revision = controller.revision;

      expect(controller.beginTurn(turnId: 7, revision: revision), isTrue);
      expect(controller.markReplying(turnId: 7), isTrue);
      expect(controller.appendReplyStrokes(turnId: 7, strokes: [strokeAt(64)]),
          isTrue);

      controller.addUserStroke(strokeAt(32));

      expect(invalidatedTurns, [7]);
      expect(controller.currentTurnId, isNull);
      expect(controller.replyStrokes, isEmpty);
      expect(controller.oracleState, OracleState.idle);
    });

    test(
        'new revision can be archived once after an earlier revision was archived',
        () {
      final controller = WritingDocumentController();
      addTearDown(controller.dispose);
      controller.addUserStroke(strokeAt(8));
      expect(controller.markArchived(), isTrue);

      controller.addUserStroke(strokeAt(32));

      expect(controller.archiveState, ArchiveState.ready);
      expect(controller.markArchived(), isTrue);
      expect(controller.markArchived(), isFalse);
    });

    test('erasing a user stroke invalidates the turn and starts a new debounce',
        () {
      fakeAsync((async) {
        final invalidatedTurns = <int>[];
        final dueSnapshots = <WritingDocumentSnapshot>[];
        final controller = WritingDocumentController(
          onAutoOracleDue: dueSnapshots.add,
          onTurnInvalidated: invalidatedTurns.add,
        );
        addTearDown(controller.dispose);
        controller.addUserStroke(strokeAt(8));
        controller.addUserStroke(strokeAt(32));
        expect(controller.beginTurn(turnId: 8, revision: controller.revision),
            isTrue);

        controller.setEraser(true);
        expect(controller.eraseUserStrokes([0]), isTrue);

        expect(controller.isEraser, isTrue);
        expect(controller.userStrokes, hasLength(1));
        expect(invalidatedTurns, [8]);
        async.elapse(const Duration(seconds: 2));
        expect(dueSnapshots, hasLength(1));
        expect(dueSnapshots.single.userStrokes, hasLength(1));
      });
    });

    test(
        'reply events enter replying and stale terminal events cannot end a newer turn',
        () {
      final controller = WritingDocumentController();
      addTearDown(controller.dispose);
      controller.addUserStroke(strokeAt(8));
      expect(controller.beginTurn(turnId: 10, revision: controller.revision),
          isTrue);

      expect(controller.appendReplyStrokes(turnId: 10, strokes: [strokeAt(64)]),
          isTrue);
      expect(controller.oracleState, OracleState.replying);
      controller.addUserStroke(strokeAt(32));
      expect(controller.beginTurn(turnId: 11, revision: controller.revision),
          isTrue);

      expect(controller.completeTurn(turnId: 10), isFalse);
      expect(controller.markNoResponse(turnId: 10), isFalse);
      expect(controller.currentTurnId, 11);
      expect(controller.oracleState, OracleState.thinking);
    });

    test('undo invalidates a reply and an empty page never schedules a turn',
        () {
      fakeAsync((async) {
        final invalidatedTurns = <int>[];
        final dueSnapshots = <WritingDocumentSnapshot>[];
        final controller = WritingDocumentController(
          onAutoOracleDue: dueSnapshots.add,
          onTurnInvalidated: invalidatedTurns.add,
        );
        addTearDown(controller.dispose);

        controller.addUserStroke(strokeAt(8));
        expect(controller.beginTurn(turnId: 3, revision: controller.revision),
            isTrue);
        expect(
            controller.appendReplyStrokes(turnId: 3, strokes: [strokeAt(64)]),
            isTrue);

        expect(controller.undo(), isTrue);
        expect(controller.userStrokes, isEmpty);
        expect(controller.replyStrokes, isEmpty);
        expect(invalidatedTurns, [3]);

        async.elapse(const Duration(seconds: 3));
        expect(dueSnapshots, isEmpty);
      });
    });

    test('rejects a stale turn and ignores stale reply events', () {
      final controller = WritingDocumentController();
      addTearDown(controller.dispose);
      controller.addUserStroke(strokeAt(8));
      final staleRevision = controller.revision;
      controller.addUserStroke(strokeAt(32));

      expect(controller.beginTurn(turnId: 4, revision: staleRevision), isFalse);
      expect(controller.markReplying(turnId: 4), isFalse);
      expect(controller.appendReplyStrokes(turnId: 4, strokes: [strokeAt(64)]),
          isFalse);
      expect(controller.replyStrokes, isEmpty);
      expect(controller.currentTurnId, isNull);
    });

    test('disposing cancels a pending auto-oracle intent', () {
      fakeAsync((async) {
        final dueSnapshots = <WritingDocumentSnapshot>[];
        final controller = WritingDocumentController(
          onAutoOracleDue: dueSnapshots.add,
        );
        controller.addUserStroke(strokeAt(8));
        controller.dispose();

        async.elapse(const Duration(seconds: 3));
        expect(dueSnapshots, isEmpty);
      });
    });

    test('disposing an active turn notifies the coordinator to cancel it', () {
      final invalidatedTurns = <int>[];
      final controller = WritingDocumentController(
        onTurnInvalidated: invalidatedTurns.add,
      );
      controller.addUserStroke(strokeAt(8));
      expect(controller.beginTurn(turnId: 12, revision: controller.revision),
          isTrue);

      controller.dispose();

      expect(invalidatedTurns, [12]);
    });

    test('clear requires confirmation and cancels pending oracle work', () {
      final invalidatedTurns = <int>[];
      final controller = WritingDocumentController(
        onTurnInvalidated: invalidatedTurns.add,
      );
      addTearDown(controller.dispose);
      controller.addUserStroke(strokeAt(8));
      expect(controller.beginTurn(turnId: 9, revision: controller.revision),
          isTrue);

      controller.requestClear();
      expect(controller.clearConfirmationPending, isTrue);
      controller.cancelClear();
      expect(controller.userStrokes, hasLength(1));

      controller.requestClear();
      controller.confirmClear();
      expect(controller.userStrokes, isEmpty);
      expect(controller.currentTurnId, isNull);
      expect(invalidatedTurns, [9]);
    });
  });
}
