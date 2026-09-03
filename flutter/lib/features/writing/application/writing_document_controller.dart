import 'dart:async';
import 'dart:collection';

import 'package:flutter/foundation.dart';

import '../domain/ink_stroke.dart';

/// The local state shown for an automatic oracle turn.
enum OracleState { idle, thinking, replying, noResponse }

/// Whether the current user-ink revision has been archived.
enum ArchiveState { ready, archived }

/// Immutable user ink passed to the future oracle coordinator.
///
/// Reply strokes deliberately never leave the document controller in this
/// snapshot: only the user's explicitly authored page may be exported later.
class WritingDocumentSnapshot {
  WritingDocumentSnapshot({
    required List<InkStroke> userStrokes,
    required this.revision,
  }) : userStrokes = UnmodifiableListView(List.of(userStrokes));

  final UnmodifiableListView<InkStroke> userStrokes;
  final int revision;
}

/// Owns a single writing page and keeps asynchronous oracle turns from
/// crossing user-ink revisions.
///
/// It intentionally has no knowledge of pointer sampling, PNG export, FFI,
/// network services, consent, credentials, or persistence. A coordinator may
/// export a [WritingDocumentSnapshot] after [onAutoOracleDue] fires and then
/// call [beginTurn] when it has assigned a native turn identifier.
class WritingDocumentController extends ChangeNotifier {
  WritingDocumentController({
    Duration autoOracleDelay = const Duration(seconds: 2),
    this.onAutoOracleDue,
    this.onTurnInvalidated,
  }) : _autoOracleDelay = autoOracleDelay;

  Duration _autoOracleDelay;
  final void Function(WritingDocumentSnapshot snapshot)? onAutoOracleDue;
  final void Function(int turnId)? onTurnInvalidated;

  final List<InkStroke> _userStrokes = [];
  final List<InkStroke> _replyStrokes = [];
  Timer? _autoOracleTimer;
  int? _activeTurnId;
  int? _autoOracleDeliveredRevision;
  bool _disposed = false;

  bool _isEraser = false;
  bool _clearConfirmationPending = false;
  int _revision = 0;
  OracleState _oracleState = OracleState.idle;
  ArchiveState _archiveState = ArchiveState.ready;

  UnmodifiableListView<InkStroke> get userStrokes =>
      UnmodifiableListView(_userStrokes);
  UnmodifiableListView<InkStroke> get replyStrokes =>
      UnmodifiableListView(_replyStrokes);
  bool get isEraser => _isEraser;
  bool get canUndo => _userStrokes.isNotEmpty;
  bool get clearConfirmationPending => _clearConfirmationPending;
  Duration get autoOracleDelay => _autoOracleDelay;
  int get revision => _revision;
  int? get currentTurnId => _activeTurnId;
  OracleState get oracleState => _oracleState;
  ArchiveState get archiveState => _archiveState;

  void addUserStroke(InkStroke stroke) {
    if (stroke.points.isEmpty) return;
    _userStrokes.add(stroke);
    _commitUserInkChange();
  }

  void setEraser(bool enabled) {
    if (_isEraser == enabled) return;
    _isEraser = enabled;
    notifyListeners();
  }

  /// Removes complete user strokes selected by the canvas' hit testing.
  ///
  /// Partial stroke splitting belongs to the pointer/geometry layer and is not
  /// inferred from this controller's document-state responsibility.
  bool eraseUserStrokes(Iterable<int> indices) {
    final selected = indices.toSet();
    final hasValidIndex = selected.any(
      (index) => index >= 0 && index < _userStrokes.length,
    );
    if (!hasValidIndex) return false;

    final remaining = <InkStroke>[];
    for (var index = 0; index < _userStrokes.length; index++) {
      if (!selected.contains(index)) remaining.add(_userStrokes[index]);
    }
    _userStrokes
      ..clear()
      ..addAll(remaining);
    _commitUserInkChange();
    return true;
  }

  bool undo() {
    if (_userStrokes.isEmpty) return false;
    _userStrokes.removeLast();
    _commitUserInkChange();
    return true;
  }

  void requestClear() {
    if (_clearConfirmationPending) return;
    _clearConfirmationPending = true;
    notifyListeners();
  }

  void cancelClear() {
    if (!_clearConfirmationPending) return;
    _clearConfirmationPending = false;
    notifyListeners();
  }

  bool confirmClear() {
    if (!_clearConfirmationPending) return false;
    _clearConfirmationPending = false;
    if (_userStrokes.isEmpty) {
      notifyListeners();
      return false;
    }
    _userStrokes.clear();
    _commitUserInkChange();
    return true;
  }

  bool markArchived() {
    if (_userStrokes.isEmpty || _archiveState == ArchiveState.archived) {
      return false;
    }
    _archiveState = ArchiveState.archived;
    notifyListeners();
    return true;
  }

  /// Updates the debounce without replacing the locally authored document.
  void updateAutoOracleDelay(Duration delay) {
    if (_autoOracleDelay == delay) return;
    _autoOracleDelay = delay;
    _autoOracleTimer?.cancel();
    _autoOracleDeliveredRevision = null;
    _scheduleAutoOracleIfNeeded();
  }

  bool beginTurn({required int turnId, required int revision}) {
    if (_activeTurnId != null ||
        _userStrokes.isEmpty ||
        revision != _revision) {
      return false;
    }
    _autoOracleTimer?.cancel();
    _activeTurnId = turnId;
    _oracleState = OracleState.thinking;
    notifyListeners();
    return true;
  }

  bool markReplying({required int turnId}) {
    if (_activeTurnId != turnId) return false;
    if (_oracleState != OracleState.replying) {
      _oracleState = OracleState.replying;
      notifyListeners();
    }
    return true;
  }

  /// Appends reply ink for the active turn. The first delivered stroke is the
  /// transition from “thinking” to “replying”.
  bool appendReplyStrokes({
    required int turnId,
    required List<InkStroke> strokes,
  }) {
    if (_activeTurnId != turnId || strokes.isEmpty) return false;
    _replyStrokes.addAll(strokes);
    _oracleState = OracleState.replying;
    notifyListeners();
    return true;
  }

  bool completeTurn({required int turnId}) {
    if (_activeTurnId != turnId) return false;
    _activeTurnId = null;
    _oracleState = OracleState.idle;
    notifyListeners();
    return true;
  }

  bool markNoResponse({required int turnId}) {
    if (_activeTurnId != turnId) return false;
    _activeTurnId = null;
    _replyStrokes.clear();
    _oracleState = OracleState.noResponse;
    notifyListeners();
    return true;
  }

  /// Records a safe, generic failure before a native turn identifier exists.
  ///
  /// This only affects the matching current revision, so an export or submit
  /// error cannot overwrite the state of newer user handwriting.
  bool markNoResponseForRevision({required int revision}) {
    if (_activeTurnId != null ||
        _userStrokes.isEmpty ||
        revision != _revision) {
      return false;
    }
    _replyStrokes.clear();
    _oracleState = OracleState.noResponse;
    notifyListeners();
    return true;
  }

  void _commitUserInkChange() {
    _autoOracleTimer?.cancel();
    _autoOracleDeliveredRevision = null;
    _revision++;
    _archiveState = ArchiveState.ready;
    _clearReplyAndInvalidateActiveTurn();
    _scheduleAutoOracleIfNeeded();
    notifyListeners();
  }

  void _clearReplyAndInvalidateActiveTurn() {
    final turnId = _activeTurnId;
    _activeTurnId = null;
    _replyStrokes.clear();
    _oracleState = OracleState.idle;
    if (turnId != null) onTurnInvalidated?.call(turnId);
  }

  void _scheduleAutoOracleIfNeeded() {
    if (_userStrokes.isEmpty) return;
    final scheduledRevision = _revision;
    _autoOracleTimer = Timer(_autoOracleDelay, () {
      if (_disposed ||
          _userStrokes.isEmpty ||
          _revision != scheduledRevision ||
          _autoOracleDeliveredRevision == scheduledRevision) {
        return;
      }
      _autoOracleDeliveredRevision = scheduledRevision;
      onAutoOracleDue?.call(
        WritingDocumentSnapshot(
          userStrokes: _userStrokes,
          revision: scheduledRevision,
        ),
      );
    });
  }

  @override
  void dispose() {
    _disposed = true;
    _autoOracleTimer?.cancel();
    _clearReplyAndInvalidateActiveTurn();
    super.dispose();
  }
}
