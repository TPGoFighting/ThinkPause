import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:think_pause/features/writing/domain/ink_stroke.dart';
import 'package:think_pause/features/writing/presentation/writing_canvas.dart';

void main() {
  InkStroke strokeAt(double x) => InkStroke([
        InkPoint(position: Offset(x, 24), pressure: 0.8),
        InkPoint(position: Offset(x + 12, 36), pressure: 1.1),
      ]);

  testWidgets('emits completed pointer strokes to its owner', (tester) async {
    final completedStrokes = <InkStroke>[];
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 320,
            height: 420,
            child: WritingCanvas(
              userStrokes: [strokeAt(8)],
              replyStrokes: const [],
              isEraser: false,
              onStrokeCompleted: completedStrokes.add,
              onEraseUserStrokeIndices: (_) {},
            ),
          ),
        ),
      ),
    );

    final canvas = find.bySemanticsLabel('手写画布');
    expect(canvas, findsOneWidget);
    expect(find.text('撤销'), findsNothing);
    expect(find.text('清空'), findsNothing);

    final gesture = await tester.startGesture(tester.getCenter(canvas));
    await gesture.moveBy(const Offset(24, 12));
    await gesture.up();

    expect(completedStrokes, hasLength(1));
    expect(completedStrokes.single.points, hasLength(3));
  });

  testWidgets('reports only hit user-stroke indices while erasing',
      (tester) async {
    final erasedIndices = <int>[];
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 320,
            height: 420,
            child: WritingCanvas(
              userStrokes: [strokeAt(80)],
              replyStrokes: [strokeAt(160)],
              isEraser: true,
              onStrokeCompleted: (_) {},
              onEraseUserStrokeIndices: erasedIndices.addAll,
            ),
          ),
        ),
      ),
    );

    final canvas = find.bySemanticsLabel('手写画布');
    expect(
      tester.getSemantics(canvas).hint,
      contains('橡皮擦已开启'),
    );

    final origin = tester.getTopLeft(canvas);
    final gesture = await tester.startGesture(origin + const Offset(86, 28));
    await gesture.moveBy(const Offset(10, 8));
    await gesture.up();

    expect(erasedIndices, [0]);
  });

  testWidgets('ignores a second pointer while an active stroke is in progress',
      (tester) async {
    final completedStrokes = <InkStroke>[];
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 320,
            height: 420,
            child: WritingCanvas(
              userStrokes: const [],
              replyStrokes: const [],
              isEraser: false,
              onStrokeCompleted: completedStrokes.add,
              onEraseUserStrokeIndices: (_) {},
            ),
          ),
        ),
      ),
    );

    final canvas = find.bySemanticsLabel('手写画布');
    final origin = tester.getTopLeft(canvas);
    final primaryStart = origin + const Offset(48, 48);
    final primary = await tester.startGesture(primaryStart, pointer: 1);
    await primary.moveBy(const Offset(24, 12));
    final secondary =
        await tester.startGesture(origin + const Offset(160, 120), pointer: 2);
    await secondary.moveBy(const Offset(24, 12));
    await secondary.up();
    await primary.up();

    expect(completedStrokes, hasLength(1));
    expect(
        completedStrokes.single.points.first.position, primaryStart - origin);
  });

  testWidgets('erases a long user-stroke when the eraser crosses its midpoint',
      (tester) async {
    final erasedIndices = <int>[];
    final longStroke = InkStroke([
      const InkPoint(position: Offset(40, 80), pressure: 1),
      const InkPoint(position: Offset(280, 80), pressure: 1),
    ]);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 320,
            height: 420,
            child: WritingCanvas(
              userStrokes: [longStroke],
              replyStrokes: const [],
              isEraser: true,
              onStrokeCompleted: (_) {},
              onEraseUserStrokeIndices: erasedIndices.addAll,
            ),
          ),
        ),
      ),
    );

    final canvas = find.bySemanticsLabel('手写画布');
    final origin = tester.getTopLeft(canvas);
    final gesture = await tester.startGesture(origin + const Offset(160, 80));
    await gesture.up();

    expect(erasedIndices, [0]);
  });
}
