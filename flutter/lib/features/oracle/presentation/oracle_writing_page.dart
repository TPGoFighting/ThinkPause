import 'dart:async';

import 'package:flutter/widgets.dart';

import '../../../core/ffi/think_pause_core.dart';
import '../../writing/presentation/writing_page.dart';
import '../application/oracle_writing_session.dart';
import '../domain/oracle_access.dart';

/// The explicit, local composition root for a consented oracle writing page.
///
/// It owns exactly one canvas boundary, exporter, document and native-session
/// coordinator. Callers must supply both the FFI core and the consent-aware
/// access repository; this widget deliberately provides neither a service URL
/// nor credentials. Polling is local, single-flight, and active only while a
/// turn exists.
class OracleWritingPage extends StatefulWidget {
  const OracleWritingPage({
    super.key,
    required this.core,
    required this.accessRepository,
    this.autoOracleDelay = const Duration(seconds: 2),
    this.pollingInterval = const Duration(milliseconds: 300),
  });

  final ThinkPauseCore core;
  final OracleAccessRepository accessRepository;
  final Duration autoOracleDelay;
  final Duration pollingInterval;

  @override
  State<OracleWritingPage> createState() => _OracleWritingPageState();
}

class _OracleWritingPageState extends State<OracleWritingPage> {
  late final _CurrentOracleAccessRepository _currentAccessRepository;
  OracleWritingSession? _session;
  Timer? _pollingTimer;
  bool _pollInProgress = false;
  int _sessionGeneration = 0;

  @override
  void initState() {
    super.initState();
    _validatePollingInterval(widget.pollingInterval);
    _currentAccessRepository = _CurrentOracleAccessRepository(
      widget.accessRepository,
    );
    _startSession();
  }

  void _validatePollingInterval(Duration interval) {
    if (interval <= Duration.zero) {
      throw ArgumentError.value(
        interval,
        'pollingInterval',
        'must be greater than zero',
      );
    }
  }

  void _startSession() {
    _session = OracleWritingSession(
      core: widget.core,
      accessRepository: _currentAccessRepository,
      autoOracleDelay: widget.autoOracleDelay,
    );
    _startPolling();
  }

  void _startPolling() {
    _pollingTimer?.cancel();
    final generation = ++_sessionGeneration;
    _pollingTimer = Timer.periodic(widget.pollingInterval, (_) {
      unawaited(_pollOnce(generation));
    });
  }

  Future<void> _pollOnce(int generation) async {
    final session = _session;
    if (generation != _sessionGeneration ||
        session == null ||
        _pollInProgress ||
        session.document.currentTurnId == null) {
      return;
    }
    _pollInProgress = true;
    try {
      await session.pollOnce();
    } finally {
      if (generation == _sessionGeneration) _pollInProgress = false;
    }
  }

  @override
  void didUpdateWidget(covariant OracleWritingPage oldWidget) {
    super.didUpdateWidget(oldWidget);
    final accessChanged =
        !identical(oldWidget.accessRepository, widget.accessRepository);
    if (accessChanged) {
      _currentAccessRepository.replace(widget.accessRepository);
      final session = _session;
      if (session != null) unawaited(session.invalidateAccess());
    }
    if (!identical(oldWidget.core, widget.core)) {
      _replaceSession();
      return;
    }
    final session = _session;
    if (session != null &&
        oldWidget.autoOracleDelay != widget.autoOracleDelay) {
      session.updateAutoOracleDelay(widget.autoOracleDelay);
    }
    if (oldWidget.pollingInterval != widget.pollingInterval) {
      _validatePollingInterval(widget.pollingInterval);
      _pollInProgress = false;
      _startPolling();
    }
  }

  void _replaceSession() {
    _pollingTimer?.cancel();
    _pollingTimer = null;
    _pollInProgress = false;
    _sessionGeneration++;
    final previous = _session;
    _session = null;
    if (previous == null) {
      _startSession();
      return;
    }
    unawaited(_disposeThenReplace(previous, _sessionGeneration));
  }

  Future<void> _disposeThenReplace(
    OracleWritingSession previous,
    int generation,
  ) async {
    try {
      await previous.dispose();
    } catch (_) {
      // Keep the page fail-closed if native cleanup fails.
      return;
    }
    if (!mounted || generation != _sessionGeneration) return;
    setState(_startSession);
  }

  @override
  void dispose() {
    _pollingTimer?.cancel();
    _sessionGeneration++;
    final session = _session;
    _session = null;
    unawaited(_currentAccessRepository.dispose());
    if (session != null) unawaited(_disposeSilently(session));
    super.dispose();
  }

  Future<void> _disposeSilently(OracleWritingSession session) async {
    try {
      await session.dispose();
    } catch (_) {
      // A disposed page cannot surface native cleanup errors safely.
    }
  }

  @override
  Widget build(BuildContext context) {
    final session = _session;
    if (session == null) return const SizedBox.shrink();
    return WritingPage(
      controller: session.document,
      canvasExportBoundary: session.canvasExportBoundary,
    );
  }
}

class _CurrentOracleAccessRepository implements OracleAccessRepository {
  _CurrentOracleAccessRepository(OracleAccessRepository delegate)
      : _delegate = delegate {
    _bindDelegateChanges(delegate);
  }

  OracleAccessRepository _delegate;
  final _changes = StreamController<OracleAccess>.broadcast();
  StreamSubscription<OracleAccess>? _delegateChanges;
  int _delegateGeneration = 0;

  @override
  Stream<OracleAccess> get changes => _changes.stream;

  void replace(OracleAccessRepository delegate) {
    _delegate = delegate;
    unawaited(_delegateChanges?.cancel() ?? Future<void>.value());
    _bindDelegateChanges(delegate);
  }

  @override
  Future<OracleAccess> currentAccess() => _delegate.currentAccess();

  void _bindDelegateChanges(OracleAccessRepository delegate) {
    final generation = ++_delegateGeneration;
    unawaited(_publishCurrentAccess(delegate, generation));
    _delegateChanges = delegate.changes.listen(
      (access) {
        if (generation == _delegateGeneration) _changes.add(access);
      },
      onError: (Object error, StackTrace stackTrace) {
        if (generation == _delegateGeneration) {
          _changes.addError(error, stackTrace);
        }
      },
      onDone: () {
        if (generation == _delegateGeneration) {
          _changes.addError(StateError('oracle_access_stream_closed'));
        }
      },
    );
  }

  Future<void> _publishCurrentAccess(
    OracleAccessRepository delegate,
    int generation,
  ) async {
    try {
      final access = await delegate.currentAccess();
      if (generation == _delegateGeneration) _changes.add(access);
    } catch (error, stackTrace) {
      if (generation == _delegateGeneration) {
        _changes.addError(error, stackTrace);
      }
    }
  }

  Future<void> dispose() async {
    _delegateGeneration++;
    await _delegateChanges?.cancel();
    await _changes.close();
  }
}
