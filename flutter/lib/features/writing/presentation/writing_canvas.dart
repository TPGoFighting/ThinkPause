import 'package:flutter/material.dart';

import '../domain/ink_stroke.dart';

/// Low-latency, local-only handwriting surface.
///
/// Exporting to PNG, erasing, and native reply strokes will be layered on this
/// component once the FFI core and consent flow are available.
class WritingCanvas extends StatefulWidget {
  const WritingCanvas({super.key, required this.strokes});

  final List<InkStroke> strokes;

  @override
  State<WritingCanvas> createState() => _WritingCanvasState();
}

class _WritingCanvasState extends State<WritingCanvas> {
  final List<InkStroke> _localStrokes = [];
  List<InkPoint>? _activePoints;

  List<InkStroke> get _allStrokes => [...widget.strokes, ..._localStrokes];

  void undo() {
    if (_localStrokes.isEmpty) return;
    setState(_localStrokes.removeLast);
  }

  void clear() => setState(_localStrokes.clear);

  void _startStroke(PointerDownEvent event) {
    setState(() => _activePoints = [_pointFrom(event)]);
  }

  void _extendStroke(PointerEvent event) {
    final points = _activePoints;
    if (points == null) return;
    setState(() => points.add(_pointFrom(event)));
  }

  void _finishStroke(PointerEvent event) {
    final points = _activePoints;
    if (points == null) return;

    points.add(_pointFrom(event));
    setState(() {
      _localStrokes.add(InkStroke(points));
      _activePoints = null;
    });
  }

  void _cancelStroke(PointerCancelEvent event) {
    if (_activePoints == null) return;
    setState(() => _activePoints = null);
  }

  InkPoint _pointFrom(PointerEvent event) => InkPoint(
        position: event.localPosition,
        pressure: event.pressure.clamp(0.1, 2.0).toDouble(),
      );

  @override
  Widget build(BuildContext context) {
    final active = _activePoints;
    final strokes = active == null
        ? _allStrokes
        : [..._allStrokes, InkStroke(active)];

    return Column(
      children: [
        Expanded(
          child: Semantics(
            label: '手写画布',
            hint: '在此区域书写。',
            child: Listener(
              behavior: HitTestBehavior.opaque,
              onPointerDown: _startStroke,
              onPointerMove: _extendStroke,
              onPointerUp: _finishStroke,
              onPointerCancel: _cancelStroke,
              child: RepaintBoundary(
                child: CustomPaint(
                  painter: _InkPainter(strokes),
                  child: const SizedBox.expand(),
                ),
              ),
            ),
          ),
        ),
        SafeArea(
          top: false,
          child: Padding(
            padding: const EdgeInsets.all(12),
            child: Row(
              mainAxisAlignment: MainAxisAlignment.end,
              children: [
                TextButton.icon(
                  onPressed: undo,
                  icon: const Icon(Icons.undo),
                  label: const Text('撤销'),
                ),
                const SizedBox(width: 8),
                TextButton.icon(
                  onPressed: clear,
                  icon: const Icon(Icons.delete_outline),
                  label: const Text('清空'),
                ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}

class _InkPainter extends CustomPainter {
  const _InkPainter(this.strokes);

  final List<InkStroke> strokes;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.drawColor(const Color(0xfffaf4e8), BlendMode.src);
    for (final stroke in strokes) {
      if (stroke.points.isEmpty) continue;
      final paint = Paint()
        ..color = const Color(0xff28231f)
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
      oldDelegate.strokes != strokes;
}
