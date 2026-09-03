import 'dart:async';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

import '../../../core/ffi/core_event.dart';
import '../../writing/application/writing_document_controller.dart';
import '../../writing/presentation/writing_canvas.dart';
import 'oracle_session_controller.dart';

typedef CanvasFrameSynchronizer = Future<void> Function();

/// A non-sensitive export failure that is safe to map to the generic oracle
/// unavailable state. It intentionally carries no renderer, page, or PNG data.
class CanvasPageSubmissionException implements Exception {
  const CanvasPageSubmissionException(this.code);

  final String code;

  @override
  String toString() => 'CanvasPageSubmissionException($code)';
}

/// Captures the existing canvas-only [RepaintBoundary] into an in-memory PNG.
///
/// This adapter never writes a file, takes a full-page screenshot, logs image
/// data, or retains pixels after [export] completes. The caller remains
/// responsible for checking explicit consent before invoking it.
class CanvasPageSubmissionExporter implements PageSubmissionExporter {
  CanvasPageSubmissionExporter(
    this.exportBoundary, {
    this.maxPngBytes = OracleSessionController.maxPageBytes,
    this.pixelRatio = 1,
    this.maxRasterPixels = defaultMaxRasterPixels,
    CanvasFrameSynchronizer? frameSynchronizer,
  }) : _frameSynchronizer = frameSynchronizer ?? _waitForNextFrame;

  static const double maxLogicalDimension = 16384;
  static const double maxPixelRatio = 2;
  static const int maxRasterDimension = 4096;
  static const int defaultMaxRasterPixels = 4 * 1024 * 1024;

  final WritingCanvasExportBoundary exportBoundary;
  final int maxPngBytes;
  final double pixelRatio;
  final int maxRasterPixels;
  final CanvasFrameSynchronizer _frameSynchronizer;

  @override
  Future<PageSubmission> export(WritingDocumentSnapshot snapshot) async {
    if (snapshot.userStrokes.isEmpty) {
      throw const CanvasPageSubmissionException('empty_snapshot');
    }
    await _frameSynchronizer();
    final boundary = _boundaryOrThrow();
    if (boundary.debugNeedsPaint) {
      throw const CanvasPageSubmissionException('frame_not_ready');
    }
    final size = boundary.size;
    if (!_isValidSize(size) ||
        !_isValidRaster(size) ||
        maxPngBytes <= 0 ||
        maxPngBytes > OracleSessionController.maxPageBytes ||
        maxRasterPixels <= 0 ||
        maxRasterPixels > defaultMaxRasterPixels) {
      throw const CanvasPageSubmissionException('invalid_dimensions');
    }

    late final ui.Image image;
    try {
      image = await boundary.toImage(pixelRatio: pixelRatio);
    } catch (_) {
      throw const CanvasPageSubmissionException('capture_failed');
    }

    try {
      final byteData = await image.toByteData(format: ui.ImageByteFormat.png);
      if (byteData == null || byteData.lengthInBytes == 0) {
        throw const CanvasPageSubmissionException('png_empty');
      }
      if (byteData.lengthInBytes > maxPngBytes) {
        throw const CanvasPageSubmissionException('png_too_large');
      }
      return PageSubmission(
        pngBytes: Uint8List.fromList(
          byteData.buffer.asUint8List(
            byteData.offsetInBytes,
            byteData.lengthInBytes,
          ),
        ),
        logicalWidth: size.width,
        logicalHeight: size.height,
      );
    } on CanvasPageSubmissionException {
      rethrow;
    } catch (_) {
      throw const CanvasPageSubmissionException('png_encoding_failed');
    } finally {
      image.dispose();
    }
  }

  RenderRepaintBoundary _boundaryOrThrow() {
    final renderObject =
        exportBoundary.repaintBoundaryKey.currentContext?.findRenderObject();
    if (renderObject is! RenderRepaintBoundary) {
      throw const CanvasPageSubmissionException('boundary_unavailable');
    }
    return renderObject;
  }

  bool _isValidSize(Size size) =>
      size.width.isFinite &&
      size.height.isFinite &&
      size.width > 0 &&
      size.height > 0 &&
      size.width <= maxLogicalDimension &&
      size.height <= maxLogicalDimension;

  bool _isValidRaster(Size size) {
    if (!pixelRatio.isFinite || pixelRatio < 1 || pixelRatio > maxPixelRatio) {
      return false;
    }
    final rasterWidth = (size.width * pixelRatio).ceil();
    final rasterHeight = (size.height * pixelRatio).ceil();
    if (rasterWidth <= 0 ||
        rasterHeight <= 0 ||
        rasterWidth > maxRasterDimension ||
        rasterHeight > maxRasterDimension) {
      return false;
    }
    return rasterWidth * rasterHeight <= maxRasterPixels;
  }

  static Future<void> _waitForNextFrame() {
    final completed = Completer<void>();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!completed.isCompleted) completed.complete();
    });
    WidgetsBinding.instance.ensureVisualUpdate();
    return completed.future;
  }
}
