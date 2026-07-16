import 'dart:async';
import 'dart:ui';

import '../../../core/ffi/core_event.dart';
import '../../../core/ffi/think_pause_core.dart';
import '../../writing/application/writing_document_controller.dart';
import '../../writing/domain/ink_stroke.dart';
import '../domain/oracle_access.dart';

/// Exports user-authored ink only from the writing canvas boundary.
///
/// The presentation adapter will use a canvas-only [RepaintBoundary]. It must
/// not include toolbars, oracle state, or any persisted content from another
/// page.
abstract interface class PageSubmissionExporter {
  Future<PageSubmission> export(WritingDocumentSnapshot snapshot);
}

/// Coordinates one local document with an explicitly consented native turn.
///
/// This controller deliberately has no default service, network client, or
/// credential storage. It checks [OracleAccessRepository] before requesting a
/// PNG, and only talks to [ThinkPauseCore] after that gate has passed.
class OracleSessionController {
  factory OracleSessionController({
    required ThinkPauseCore core,
    required OracleAccessRepository accessRepository,
    required PageSubmissionExporter pageExporter,
    Duration autoOracleDelay = const Duration(seconds: 2),
  }) {
    late OracleSessionController session;
    final document = WritingDocumentController(
      autoOracleDelay: autoOracleDelay,
      onAutoOracleDue: (snapshot) =>
          unawaited(session.submitSnapshot(snapshot)),
      onTurnInvalidated: (turnId) => unawaited(session._cancelTurn(turnId)),
    );
    session = OracleSessionController._(
      core: core,
      accessRepository: accessRepository,
      pageExporter: pageExporter,
      document: document,
    );
    return session;
  }

  OracleSessionController._({
    required this.core,
    required this.accessRepository,
    required this.pageExporter,
    required this.document,
  });

  static const int maxPageBytes = 16 * 1024 * 1024;

  final ThinkPauseCore core;
  final OracleAccessRepository accessRepository;
  final PageSubmissionExporter pageExporter;
  final WritingDocumentController document;

  final Map<int, Future<void>> _cancellations = {};
  final Map<int, Size> _turnSizes = {};
  final Set<Future<void>> _inFlightOperations = {};
  Future<void> _coreQueue = Future.value();
  int? _submittingRevision;
  bool _coreCreated = false;
  bool _disposed = false;

  /// Explicitly retries the current page after the user has just granted
  /// consent. Automatic calls enter through the document's debounce callback.
  Future<void> retryCurrentDocument() {
    if (_disposed || document.userStrokes.isEmpty) return Future.value();
    return submitSnapshot(
      WritingDocumentSnapshot(
        userStrokes: document.userStrokes,
        revision: document.revision,
      ),
    );
  }

  /// Handles one debounced user-ink snapshot without crossing revisions.
  Future<void> submitSnapshot(WritingDocumentSnapshot snapshot) =>
      _trackOperation(() => _submitSnapshot(snapshot));

  Future<void> _submitSnapshot(WritingDocumentSnapshot snapshot) async {
    if (_disposed ||
        snapshot.revision != document.revision ||
        _submittingRevision == snapshot.revision ||
        document.currentTurnId != null) {
      return;
    }
    _submittingRevision = snapshot.revision;
    try {
      final access = await _currentAccess();
      if (!_matches(snapshot) || !access.allowsSubmission) return;

      final submission = await pageExporter.export(snapshot);
      if (!_matches(snapshot)) return;
      if (!_isValidSubmission(submission)) {
        document.markNoResponseForRevision(revision: snapshot.revision);
        return;
      }

      final verifiedAccess = await _currentAccess();
      if (!_matches(snapshot) ||
          !verifiedAccess.allowsSubmission ||
          verifiedAccess.version != access.version) {
        return;
      }

      final initialized = await _runCore(() async {
        final queuedAccess = await _currentAccess();
        if (!_matches(snapshot) ||
            !queuedAccess.allowsSubmission ||
            queuedAccess.version != verifiedAccess.version) {
          return false;
        }
        if (_coreCreated) {
          await core.configure(queuedAccess.configuration!);
        } else {
          await core.create(queuedAccess.configuration!);
          _coreCreated = true;
        }
        return true;
      });
      if (!initialized || !_matches(snapshot)) return;
      if (!_matches(snapshot)) return;

      final turnId = await _runCore<int?>(() async {
        final queuedAccess = await _currentAccess();
        if (!_matches(snapshot) ||
            !queuedAccess.allowsSubmission ||
            queuedAccess.version != verifiedAccess.version) {
          return null;
        }
        return core.submitPage(submission);
      });
      if (turnId == null) return;
      if (!_matches(snapshot) ||
          !document.beginTurn(turnId: turnId, revision: snapshot.revision)) {
        await _cancelTurn(turnId);
        return;
      }
      _turnSizes[turnId] = Size(
        submission.logicalWidth,
        submission.logicalHeight,
      );
    } catch (_) {
      if (!_disposed) {
        document.markNoResponseForRevision(revision: snapshot.revision);
      }
    } finally {
      if (_submittingRevision == snapshot.revision) {
        _submittingRevision = null;
      }
    }
  }

  /// Applies at most one event. A timer or frame scheduler can call this
  /// method later; keeping it single-step makes polling deterministic in tests.
  Future<void> pollOnce() => _trackOperation(_pollOnce);

  Future<void> _pollOnce() async {
    if (_disposed) return;
    CoreEvent? event;
    try {
      event = await _runCore(core.pollEvent);
    } catch (_) {
      final turnId = document.currentTurnId;
      if (turnId != null) {
        _finishNoResponse(turnId);
      }
      return;
    }
    if (_disposed || event == null || event.turnId != document.currentTurnId) {
      return;
    }

    switch (event.kind) {
      case CoreEventKind.idle:
      case CoreEventKind.submitted:
      case CoreEventKind.thinking:
      case CoreEventKind.textDelta:
        return;
      case CoreEventKind.replyStrokes:
        final strokes = _mapReplyStrokes(event);
        if (strokes.isNotEmpty) {
          document.appendReplyStrokes(turnId: event.turnId, strokes: strokes);
        }
      case CoreEventKind.completed:
        _turnSizes.remove(event.turnId);
        if (document.replyStrokes.isEmpty) {
          document.markNoResponse(turnId: event.turnId);
        } else {
          document.completeTurn(turnId: event.turnId);
        }
      case CoreEventKind.failed:
        _finishNoResponse(event.turnId);
    }
  }

  Future<void> dispose() async {
    if (_disposed) return;
    _disposed = true;
    document.dispose();
    while (_inFlightOperations.isNotEmpty) {
      await Future.wait(_inFlightOperations.toList(growable: false));
    }
    while (_cancellations.isNotEmpty) {
      await Future.wait(_cancellations.values.toList(growable: false));
    }
    await _runCore(core.dispose);
  }

  bool _matches(WritingDocumentSnapshot snapshot) =>
      !_disposed &&
      snapshot.revision == document.revision &&
      document.userStrokes.isNotEmpty;

  bool _isValidSubmission(PageSubmission submission) =>
      submission.pngBytes.isNotEmpty &&
      submission.pngBytes.length <= maxPageBytes &&
      submission.logicalWidth.isFinite &&
      submission.logicalHeight.isFinite &&
      submission.logicalWidth > 0 &&
      submission.logicalHeight > 0 &&
      submission.logicalWidth <= 16384 &&
      submission.logicalHeight <= 16384;

  Future<OracleAccess> _currentAccess() => accessRepository.currentAccess();

  Future<void> _cancelTurn(int turnId) {
    final pending = _cancellations[turnId];
    if (pending != null) return pending;
    late final Future<void> cancellation;
    cancellation = _runCore(() async {
      try {
        await core.cancel(turnId);
      } catch (_) {
        // Cancellation is best effort and must not reveal core failures.
      }
    }).whenComplete(() {
      _cancellations.remove(turnId);
    });
    _cancellations[turnId] = cancellation;
    return cancellation;
  }

  Future<T> _runCore<T>(Future<T> Function() operation) {
    final queued = _coreQueue.then<T>((_) => operation());
    _coreQueue = queued.then<void>(
      (_) {},
      onError: (Object _, StackTrace __) {},
    );
    return queued;
  }

  Future<void> _trackOperation(Future<void> Function() operation) {
    final pending = operation();
    _inFlightOperations.add(pending);
    return pending.whenComplete(() => _inFlightOperations.remove(pending));
  }

  List<InkStroke> _mapReplyStrokes(CoreEvent event) {
    final size = _turnSizes[event.turnId];
    if (size == null) return const [];
    return event.strokes
        .where((stroke) => stroke.points.isNotEmpty)
        .map(
          (stroke) => InkStroke(
            stroke.points
                .map(
                  (point) => InkPoint(
                    position: Offset(
                      point.x.clamp(0.0, 1.0) * size.width,
                      point.y.clamp(0.0, 1.0) * size.height,
                    ),
                    pressure: point.pressure.clamp(0.0, 1.0),
                  ),
                )
                .toList(growable: false),
          ),
        )
        .toList(growable: false);
  }

  void _finishNoResponse(int turnId) {
    _turnSizes.remove(turnId);
    document.markNoResponse(turnId: turnId);
  }
}
