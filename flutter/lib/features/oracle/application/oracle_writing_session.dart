import '../../../core/ffi/think_pause_core.dart';
import 'package:flutter/foundation.dart';
import '../../writing/application/writing_document_controller.dart';
import '../../writing/presentation/writing_canvas.dart';
import '../domain/oracle_access.dart';
import 'canvas_page_submission_exporter.dart';
import 'oracle_session_controller.dart';

/// Application-level composition for one writing page and one oracle session.
///
/// It is deliberately not an app-wide singleton and does not choose a model
/// service. The application shell must provide a consent-aware repository and
/// a core implementation; tests use local fakes. Sharing this object keeps the
/// page and exporter tied to the exact same user-ink boundary.
class OracleWritingSession {
  factory OracleWritingSession({
    required ThinkPauseCore core,
    required OracleAccessRepository accessRepository,
    Duration autoOracleDelay = const Duration(seconds: 2),
  }) =>
      _create(
        core: core,
        accessRepository: accessRepository,
        autoOracleDelay: autoOracleDelay,
      );

  /// Test-only construction seam for Flutter's renderer-bound PNG capture.
  @visibleForTesting
  factory OracleWritingSession.withFrameSynchronizer({
    required ThinkPauseCore core,
    required OracleAccessRepository accessRepository,
    required CanvasFrameSynchronizer frameSynchronizer,
    Duration autoOracleDelay = const Duration(seconds: 2),
  }) =>
      _create(
        core: core,
        accessRepository: accessRepository,
        autoOracleDelay: autoOracleDelay,
        frameSynchronizer: frameSynchronizer,
      );

  static OracleWritingSession _create({
    required ThinkPauseCore core,
    required OracleAccessRepository accessRepository,
    required Duration autoOracleDelay,
    CanvasFrameSynchronizer? frameSynchronizer,
  }) {
    final canvasExportBoundary = WritingCanvasExportBoundary();
    final pageExporter = CanvasPageSubmissionExporter(
      canvasExportBoundary,
      frameSynchronizer: frameSynchronizer,
    );
    final oracleSession = OracleSessionController(
      core: core,
      accessRepository: accessRepository,
      pageExporter: pageExporter,
      autoOracleDelay: autoOracleDelay,
    );
    return OracleWritingSession._(
      canvasExportBoundary: canvasExportBoundary,
      oracleSession: oracleSession,
    );
  }

  OracleWritingSession._({
    required this.canvasExportBoundary,
    required OracleSessionController oracleSession,
  }) : _oracleSession = oracleSession;

  final WritingCanvasExportBoundary canvasExportBoundary;
  final OracleSessionController _oracleSession;

  WritingDocumentController get document => _oracleSession.document;

  Future<void> retryCurrentDocument() => _oracleSession.retryCurrentDocument();

  Future<void> pollOnce() => _oracleSession.pollOnce();

  void updateAutoOracleDelay(Duration delay) =>
      document.updateAutoOracleDelay(delay);

  Future<void> invalidateAccess() => _oracleSession.invalidateAccess();

  Future<void> dispose() => _oracleSession.dispose();
}
