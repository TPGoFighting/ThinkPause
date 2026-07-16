import 'package:flutter/material.dart';

import '../domain/ink_stroke.dart';

const _eraseHitRadius = 18.0;

/// Opaque-ish ownership token for the canvas-only export boundary.
///
/// A page and its canvas submission exporter must share this token rather
/// than passing an arbitrary page-level key to the exporter.
class WritingCanvasExportBoundary {
  WritingCanvasExportBoundary() : _repaintBoundaryKey = GlobalKey();

  final GlobalKey _repaintBoundaryKey;

  GlobalKey get repaintBoundaryKey => _repaintBoundaryKey;
}

/// Low-latency handwriting input and rendering surface.
///
/// Completed user ink is never retained here. The document controller owns all
/// completed strokes, so undo, archive, automatic oracle turns, and stale-turn
/// invalidation share one source of truth.
class WritingCanvas extends StatefulWidget {
  const WritingCanvas({
    super.key,
    this.exportBoundary,
    required this.userStrokes,
    required this.replyStrokes,
    required this.isEraser,
    required this.onStrokeCompleted,
    required this.onEraseUserStrokeIndices,
  });

  final List<InkStroke> userStrokes;
  final List<InkStroke> replyStrokes;
  final WritingCanvasExportBoundary? exportBoundary;
  final bool isEraser;
  final ValueChanged<InkStroke> onStrokeCompleted;
  final ValueChanged<Iterable<int>> onEraseUserStrokeIndices;

  @override
  State<WritingCanvas> createState() => _WritingCanvasState();
}

class _WritingCanvasState extends State<WritingCanvas> {
  List<InkPoint>? _activePoints;
  int? _activePointer;
  final Set<int> _erasedUserStrokeIndices = {};

  void _startStroke(PointerDownEvent event) {
    if (_activePointer != null) return;
    _activePointer = event.pointer;
    if (widget.isEraser) {
      _erasedUserStrokeIndices.clear();
      _collectEraseHits(event.localPosition);
      return;
    }
    setState(() => _activePoints = [_pointFrom(event)]);
  }

  void _extendStroke(PointerEvent event) {
    if (event.pointer != _activePointer) return;
    if (widget.isEraser) {
      _collectEraseHits(event.localPosition);
      return;
    }
    final points = _activePoints;
    if (points == null) return;
    setState(() => points.add(_pointFrom(event)));
  }

  void _finishStroke(PointerUpEvent event) {
    if (event.pointer != _activePointer) return;
    _activePointer = null;
    if (widget.isEraser) {
      _collectEraseHits(event.localPosition);
      final indices = _erasedUserStrokeIndices.toList()..sort();
      _erasedUserStrokeIndices.clear();
      if (indices.isNotEmpty) widget.onEraseUserStrokeIndices(indices);
      return;
    }
    final points = _activePoints;
    if (points == null) return;

    final completed = InkStroke([...points, _pointFrom(event)]);
    setState(() => _activePoints = null);
    widget.onStrokeCompleted(completed);
  }

  void _cancelStroke(PointerCancelEvent event) {
    if (event.pointer != _activePointer) return;
    _activePointer = null;
    _erasedUserStrokeIndices.clear();
    if (_activePoints == null) return;
    setState(() => _activePoints = null);
  }

  void _collectEraseHits(Offset position) {
    for (var index = 0; index < widget.userStrokes.length; index++) {
      final stroke = widget.userStrokes[index];
      if (_strokeHits(stroke, position)) {
        _erasedUserStrokeIndices.add(index);
      }
    }
  }

  bool _strokeHits(InkStroke stroke, Offset position) {
    if (stroke.points.isEmpty) return false;
    const radiusSquared = _eraseHitRadius * _eraseHitRadius;
    if (stroke.isDot) {
      return (stroke.points.single.position - position).distanceSquared <=
          radiusSquared;
    }
    for (var index = 1; index < stroke.points.length; index++) {
      final start = stroke.points[index - 1].position;
      final end = stroke.points[index].position;
      if (_distanceSquaredToSegment(position, start, end) <= radiusSquared) {
        return true;
      }
    }
    return false;
  }

  double _distanceSquaredToSegment(Offset point, Offset start, Offset end) {
    final segment = end - start;
    final lengthSquared = segment.distanceSquared;
    if (lengthSquared == 0) return (point - start).distanceSquared;
    final fromStart = point - start;
    final projection =
        ((fromStart.dx * segment.dx) + (fromStart.dy * segment.dy)) /
            lengthSquared;
    final progress = projection.clamp(0.0, 1.0).toDouble();
    final closest = start + (segment * progress);
    return (point - closest).distanceSquared;
  }

  InkPoint _pointFrom(PointerEvent event) => InkPoint(
        position: event.localPosition,
        pressure: event.pressure.clamp(0.1, 2.0).toDouble(),
      );

  @override
  Widget build(BuildContext context) {
    final active = _activePoints;
    final previewStrokes =
        active == null ? const <InkStroke>[] : [InkStroke(active)];
    return Semantics(
      label: '手写画布',
      hint: widget.isEraser ? '橡皮擦已开启，在笔迹上滑动可擦除。' : '在此区域书写。',
      child: Listener(
        behavior: HitTestBehavior.opaque,
        onPointerDown: _startStroke,
        onPointerMove: _extendStroke,
        onPointerUp: _finishStroke,
        onPointerCancel: _cancelStroke,
        child: Stack(
          fit: StackFit.expand,
          children: [
            RepaintBoundary(
              key: widget.exportBoundary?.repaintBoundaryKey,
              child: CustomPaint(
                key: const ValueKey('user-ink-layer'),
                painter: _InkPainter(
                  userStrokes: widget.userStrokes,
                  replyStrokes: const [],
                  previewStrokes: const [],
                  paintBackground: true,
                ),
                child: const SizedBox.expand(),
              ),
            ),
            CustomPaint(
              key: const ValueKey('reply-ink-layer'),
              painter: _InkPainter(
                userStrokes: const [],
                replyStrokes: widget.replyStrokes,
                previewStrokes: previewStrokes,
                paintBackground: false,
              ),
              child: const SizedBox.expand(),
            ),
          ],
        ),
      ),
    );
  }
}

class _InkPainter extends CustomPainter {
  const _InkPainter({
    required this.userStrokes,
    required this.replyStrokes,
    required this.previewStrokes,
    required this.paintBackground,
  });

  final List<InkStroke> userStrokes;
  final List<InkStroke> replyStrokes;
  final List<InkStroke> previewStrokes;
  final bool paintBackground;

  @override
  void paint(Canvas canvas, Size size) {
    if (paintBackground) {
      canvas.drawColor(const Color(0xfffaf4e8), BlendMode.src);
    }
    _paintStrokes(canvas, userStrokes, const Color(0xff28231f));
    _paintStrokes(canvas, replyStrokes, const Color(0xff725640));
    _paintStrokes(canvas, previewStrokes, const Color(0xff28231f));
  }

  void _paintStrokes(Canvas canvas, List<InkStroke> strokes, Color color) {
    for (final stroke in strokes) {
      if (stroke.points.isEmpty) continue;
      final paint = Paint()
        ..color = color
        ..strokeCap = StrokeCap.round
        ..strokeJoin = StrokeJoin.round
        ..style = PaintingStyle.stroke;
      if (stroke.isDot) {
        final point = stroke.points.single;
        paint.style = PaintingStyle.fill;
        canvas.drawCircle(point.position, 1.6 * point.pressure, paint);
        continue;
      }
      for (var index = 1; index < stroke.points.length; index++) {
        final previous = stroke.points[index - 1];
        final current = stroke.points[index];
        paint.strokeWidth = 2.4 * ((previous.pressure + current.pressure) / 2);
        canvas.drawLine(previous.position, current.position, paint);
      }
    }
  }

  @override
  bool shouldRepaint(covariant _InkPainter oldDelegate) =>
      oldDelegate.userStrokes != userStrokes ||
      oldDelegate.replyStrokes != replyStrokes ||
      oldDelegate.previewStrokes != previewStrokes ||
      oldDelegate.paintBackground != paintBackground;
}
