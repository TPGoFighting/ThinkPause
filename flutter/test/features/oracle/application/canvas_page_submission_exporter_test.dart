import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:think_pause/features/oracle/application/canvas_page_submission_exporter.dart';
import 'package:think_pause/features/writing/application/writing_document_controller.dart';
import 'package:think_pause/features/writing/domain/ink_stroke.dart';
import 'package:think_pause/features/writing/presentation/writing_canvas.dart';

void main() {
  Future<void> immediateFrame() async {}

  WritingDocumentSnapshot snapshot() => WritingDocumentSnapshot(
        userStrokes: [
          InkStroke([
            const InkPoint(position: Offset(12, 18), pressure: 1),
            const InkPoint(position: Offset(48, 42), pressure: 1),
          ]),
        ],
        revision: 1,
      );

  testWidgets('exports only the mounted canvas boundary as in-memory PNG',
      (tester) async {
    final exportBoundary = WritingCanvasExportBoundary();
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 200,
            height: 120,
            child: WritingCanvas(
              exportBoundary: exportBoundary,
              userStrokes: snapshot().userStrokes,
              replyStrokes: const [],
              isEraser: false,
              onStrokeCompleted: (_) {},
              onEraseUserStrokeIndices: (_) {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();

    final exporter = CanvasPageSubmissionExporter(
      exportBoundary,
      frameSynchronizer: immediateFrame,
    );
    final submission = await tester.runAsync(() => exporter.export(snapshot()));
    expect(submission, isNotNull);
    final page = submission!;

    expect(page.logicalWidth, 200);
    expect(page.logicalHeight, 120);
    expect(page.pngBytes.take(8), [137, 80, 78, 71, 13, 10, 26, 10]);
  });

  testWidgets('rejects an unavailable canvas boundary without writing a file',
      (tester) async {
    final exporter = CanvasPageSubmissionExporter(
      WritingCanvasExportBoundary(),
      frameSynchronizer: immediateFrame,
    );

    expect(
      exporter.export(snapshot()),
      throwsA(
        isA<CanvasPageSubmissionException>().having(
          (error) => error.code,
          'code',
          'boundary_unavailable',
        ),
      ),
    );
  });

  testWidgets('keeps oracle reply ink outside the submitted canvas boundary',
      (tester) async {
    final exportBoundary = WritingCanvasExportBoundary();
    final userDot = InkStroke([
      const InkPoint(position: Offset(20, 20), pressure: 1),
    ]);
    final replyDot = InkStroke([
      const InkPoint(position: Offset(60, 60), pressure: 1),
    ]);
    await tester.pumpWidget(
      MaterialApp(
        home: SizedBox(
          width: 100,
          height: 100,
          child: WritingCanvas(
            exportBoundary: exportBoundary,
            userStrokes: [userDot],
            replyStrokes: [replyDot],
            isEraser: false,
            onStrokeCompleted: (_) {},
            onEraseUserStrokeIndices: (_) {},
          ),
        ),
      ),
    );
    await tester.pump();

    final boundary = find.byKey(exportBoundary.repaintBoundaryKey);
    expect(
      find.descendant(
        of: boundary,
        matching: find.byKey(const ValueKey('user-ink-layer')),
      ),
      findsOneWidget,
    );
    expect(
      find.descendant(
        of: boundary,
        matching: find.byKey(const ValueKey('reply-ink-layer')),
      ),
      findsNothing,
    );
    expect(find.byKey(const ValueKey('reply-ink-layer')), findsOneWidget);
  });

  testWidgets('rejects a PNG that exceeds the configured in-memory limit',
      (tester) async {
    final exportBoundary = WritingCanvasExportBoundary();
    await tester.pumpWidget(
      MaterialApp(
        home: SizedBox(
          width: 80,
          height: 80,
          child: WritingCanvas(
            exportBoundary: exportBoundary,
            userStrokes: snapshot().userStrokes,
            replyStrokes: const [],
            isEraser: false,
            onStrokeCompleted: (_) {},
            onEraseUserStrokeIndices: (_) {},
          ),
        ),
      ),
    );
    await tester.pump();

    final exporter = CanvasPageSubmissionExporter(
      exportBoundary,
      maxPngBytes: 1,
      frameSynchronizer: immediateFrame,
    );

    expect(
      exporter.export(snapshot()),
      throwsA(
        isA<CanvasPageSubmissionException>().having(
          (error) => error.code,
          'code',
          'png_too_large',
        ),
      ),
    );
  });

  testWidgets('rejects an unsafe physical pixel ratio before capture',
      (tester) async {
    final exportBoundary = WritingCanvasExportBoundary();
    await tester.pumpWidget(
      MaterialApp(
        home: SizedBox(
          width: 80,
          height: 80,
          child: WritingCanvas(
            exportBoundary: exportBoundary,
            userStrokes: snapshot().userStrokes,
            replyStrokes: const [],
            isEraser: false,
            onStrokeCompleted: (_) {},
            onEraseUserStrokeIndices: (_) {},
          ),
        ),
      ),
    );

    expect(
      CanvasPageSubmissionExporter(
        exportBoundary,
        pixelRatio: 3,
        frameSynchronizer: immediateFrame,
      ).export(snapshot()),
      throwsA(
        isA<CanvasPageSubmissionException>().having(
          (error) => error.code,
          'code',
          'invalid_dimensions',
        ),
      ),
    );
  });

  testWidgets('rejects a canvas whose raster pixel budget is exhausted',
      (tester) async {
    final exportBoundary = WritingCanvasExportBoundary();
    await tester.pumpWidget(
      MaterialApp(
        home: SizedBox(
          width: 80,
          height: 80,
          child: WritingCanvas(
            exportBoundary: exportBoundary,
            userStrokes: snapshot().userStrokes,
            replyStrokes: const [],
            isEraser: false,
            onStrokeCompleted: (_) {},
            onEraseUserStrokeIndices: (_) {},
          ),
        ),
      ),
    );

    expect(
      CanvasPageSubmissionExporter(
        exportBoundary,
        maxRasterPixels: 1,
        frameSynchronizer: immediateFrame,
      ).export(snapshot()),
      throwsA(
        isA<CanvasPageSubmissionException>().having(
          (error) => error.code,
          'code',
          'invalid_dimensions',
        ),
      ),
    );
  });
}
