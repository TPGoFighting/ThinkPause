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
    session._watchAccessChanges();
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
  final Map<int, int> _turnAccessVersions = {};
  final Set<Future<void>> _inFlightOperations = {};
  Future<void> _coreQueue = Future.value();
  StreamSubscription<OracleAccess>? _accessChanges;
  int? _submittingRevision;
  int _accessEpoch = 0;
  bool _accessStreamHealthy = true;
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

  /// Stops an active native turn after consent or provider access changes.
  ///
  /// Local user handwriting is deliberately retained. A replacement access
  /// repository may allow a future revision to submit, but no old reply is
  /// allowed to remain visible or complete after invalidation.
  Future<void> invalidateAccess() async {
    if (_disposed) return;
    _accessEpoch++;
    final turnId = document.currentTurnId;
    if (turnId == null) return;
    _turnSizes.remove(turnId);
    _turnAccessVersions.remove(turnId);
    document.markNoResponse(turnId: turnId);
    await _cancelTurn(turnId);
  }

  /// Handles one debounced user-ink snapshot without crossing revisions.
  Future<void> submitSnapshot(WritingDocumentSnapshot snapshot) =>
      _trackOperation(() => _submitSnapshot(snapshot));

  Future<void> _submitSnapshot(WritingDocumentSnapshot snapshot) async {
    if (_disposed ||
        !_accessStreamHealthy ||
        snapshot.revision != document.revision ||
        _submittingRevision == snapshot.revision ||
        document.currentTurnId != null) {
      return;
    }
    _submittingRevision = snapshot.revision;
    final accessEpoch = _accessEpoch;
    try {
      final access = await _currentAccess();
      if (!_matchesAccess(snapshot, accessEpoch) || !access.allowsSubmission) {
        return;
      }

      final submission = await pageExporter.export(snapshot);
      if (!_matchesAccess(snapshot, accessEpoch)) return;
      if (!_isValidSubmission(submission)) {
        document.markNoResponseForRevision(revision: snapshot.revision);
        return;
      }

      final verifiedAccess = await _currentAccess();
      if (!_matchesAccess(snapshot, accessEpoch) ||
          !verifiedAccess.allowsSubmission ||
          verifiedAccess.version != access.version) {
        return;
      }

      final initialized = await _runCore(() async {
        final queuedAccess = await _currentAccess();
        if (!_matchesAccess(snapshot, accessEpoch) ||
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
      if (!initialized || !_matchesAccess(snapshot, accessEpoch)) return;

      final turnId = await _runCore<int?>(() async {
        final queuedAccess = await _currentAccess();
        if (!_matchesAccess(snapshot, accessEpoch) ||
            !queuedAccess.allowsSubmission ||
            queuedAccess.version != verifiedAccess.version) {
          return null;
        }
        return core.submitPage(submission);
      });
      if (turnId == null) return;
      final finalAccess = await _currentAccess();
      if (!_matchesAccess(snapshot, accessEpoch) ||
          !finalAccess.allowsSubmission ||
          finalAccess.version != verifiedAccess.version ||
          !document.beginTurn(turnId: turnId, revision: snapshot.revision)) {
        await _cancelTurn(turnId);
        return;
      }
      _turnSizes[turnId] = Size(
        submission.logicalWidth,
        submission.logicalHeight,
      );
      _turnAccessVersions[turnId] = verifiedAccess.version;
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
    final activeTurnId = document.currentTurnId;
    if (activeTurnId == null) return;
    final activeAccessVersion = _turnAccessVersions[activeTurnId];
    try {
      final access = await _currentAccess();
      if (!access.allowsSubmission || access.version != activeAccessVersion) {
        await _invalidateTurnForAccess(activeTurnId);
        return;
      }
    } catch (_) {
      await _invalidateTurnForAccess(activeTurnId);
      return;
    }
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
    try {
      final access = await _currentAccess();
      if (!access.allowsSubmission || access.version != activeAccessVersion) {
        await _invalidateTurnForAccess(activeTurnId);
        return;
      }
    } catch (_) {
      await _invalidateTurnForAccess(activeTurnId);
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
        _turnAccessVersions.remove(event.turnId);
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
    final accessChangesCancellation = _accessChanges?.cancel();
    document.dispose();
    while (_inFlightOperations.isNotEmpty) {
      await Future.wait(_inFlightOperations.toList(growable: false));
    }
    while (_cancellations.isNotEmpty) {
      await Future.wait(_cancellations.values.toList(growable: false));
    }
    if (accessChangesCancellation != null) {
      unawaited(accessChangesCancellation);
    }
    await _runCore(core.dispose);
  }

  bool _matches(WritingDocumentSnapshot snapshot) =>
      !_disposed &&
      _accessStreamHealthy &&
      snapshot.revision == document.revision &&
      document.userStrokes.isNotEmpty;

  bool _matchesAccess(WritingDocumentSnapshot snapshot, int accessEpoch) =>
      _accessEpoch == accessEpoch && _matches(snapshot);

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

  void _watchAccessChanges() {
    _accessChanges = accessRepository.changes.listen(
      (_) {
        _accessStreamHealthy = true;
        unawaited(_trackOperation(invalidateAccess));
      },
      onError: (Object _, StackTrace __) => _failClosedAccessStream(),
      onDone: _failClosedAccessStream,
    );
  }

  void _failClosedAccessStream() {
    _accessStreamHealthy = false;
    unawaited(_trackOperation(invalidateAccess));
  }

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
    _turnAccessVersions.remove(turnId);
    document.markNoResponse(turnId: turnId);
  }

  Future<void> _invalidateTurnForAccess(int turnId) async {
    _turnSizes.remove(turnId);
    _turnAccessVersions.remove(turnId);
    document.markNoResponse(turnId: turnId);
    await _cancelTurn(turnId);
  }
}
