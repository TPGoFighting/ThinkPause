import 'dart:ui';

/// One pressure-aware sample collected from Flutter's raw pointer stream.
class InkPoint {
  const InkPoint({required this.position, required this.pressure});

  final Offset position;
  final double pressure;
}

/// A mutable-free input stroke. Keeping input in logical Flutter coordinates
/// lets the renderer adapt to phone, tablet, and desktop layouts.
class InkStroke {
  InkStroke(List<InkPoint> points) : points = List.unmodifiable(points);

  final List<InkPoint> points;

  bool get isDot => points.length == 1;
}
