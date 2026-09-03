import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:think_pause/features/writing/application/writing_document_controller.dart';
import 'package:think_pause/features/writing/domain/ink_stroke.dart';
import 'package:think_pause/features/writing/presentation/writing_canvas.dart';
import 'package:think_pause/features/writing/presentation/writing_page.dart';

void main() {
  testWidgets(
      'writes through the injected controller and exposes labelled controls',
      (tester) async {
    final controller = WritingDocumentController();
    addTearDown(controller.dispose);
    await tester
        .pumpWidget(MaterialApp(home: WritingPage(controller: controller)));

    expect(find.bySemanticsLabel('手写画布'), findsOneWidget);
    expect(find.text('日记库'), findsOneWidget);
    expect(find.text('设置'), findsOneWidget);
    expect(find.text('撤销'), findsOneWidget);
    expect(find.text('橡皮'), findsOneWidget);
    expect(find.text('归档'), findsOneWidget);
    expect(find.text('清空'), findsOneWidget);
    expect(find.text('请求云端回复'), findsNothing);

    final canvas = find.bySemanticsLabel('手写画布');
    final gesture = await tester.startGesture(tester.getCenter(canvas));
    await gesture.moveBy(const Offset(24, 12));
    await gesture.up();
    await tester.pump();

    expect(controller.userStrokes, hasLength(1));
    await tester.tap(find.widgetWithText(TextButton, '撤销'));
    await tester.pump();
    expect(controller.userStrokes, isEmpty);
  });

  testWidgets('keeps toolbar and oracle status outside the canvas boundary',
      (tester) async {
    final controller = WritingDocumentController();
    final exportBoundary = WritingCanvasExportBoundary();
    controller.addUserStroke(_stroke());
    await tester.pumpWidget(
      MaterialApp(
        home: WritingPage(
          controller: controller,
          canvasExportBoundary: exportBoundary,
        ),
      ),
    );

    final boundary = find.byKey(exportBoundary.repaintBoundaryKey);
    expect(boundary, findsOneWidget);
    expect(find.bySemanticsLabel('手写画布'), findsOneWidget);
    expect(
      find.descendant(of: boundary, matching: find.byType(CustomPaint)),
      findsOneWidget,
    );
    expect(
      find.descendant(of: boundary, matching: find.text('撤销')),
      findsNothing,
    );
    expect(
      find.descendant(of: boundary, matching: find.text('归档')),
      findsNothing,
    );
    controller.dispose();
  });

  testWidgets('requires visible confirmation before clearing controller ink',
      (tester) async {
    final controller = WritingDocumentController();
    addTearDown(controller.dispose);
    controller.addUserStroke(_stroke());
    await tester
        .pumpWidget(MaterialApp(home: WritingPage(controller: controller)));

    await tester.tap(find.widgetWithText(TextButton, '清空'));
    await tester.pumpAndSettle();
    expect(find.text('清空本页？'), findsOneWidget);
    expect(find.text('取消'), findsOneWidget);
    expect(find.widgetWithText(FilledButton, '清空'), findsOneWidget);

    await tester.tap(find.text('取消'));
    await tester.pumpAndSettle();
    expect(controller.userStrokes, hasLength(1));

    await tester.tap(find.widgetWithText(TextButton, '清空'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, '清空'));
    await tester.pumpAndSettle();
    expect(controller.userStrokes, isEmpty);
  });

  testWidgets('switches to a replacement injected controller', (tester) async {
    final first = WritingDocumentController();
    final replacement = WritingDocumentController();
    addTearDown(first.dispose);
    addTearDown(replacement.dispose);
    first.addUserStroke(_stroke());
    replacement.addUserStroke(_stroke());
    first.beginTurn(turnId: 1, revision: first.revision);
    replacement.beginTurn(turnId: 2, revision: replacement.revision);

    await tester.pumpWidget(MaterialApp(home: WritingPage(controller: first)));
    await tester.pumpWidget(
      MaterialApp(home: WritingPage(controller: replacement)),
    );

    await tester.tap(find.widgetWithText(TextButton, '撤销'));
    await tester.pump();

    expect(first.userStrokes, hasLength(1));
    expect(replacement.userStrokes, isEmpty);
  });
}

InkStroke _stroke() => InkStroke([
      const InkPoint(position: Offset(8, 24), pressure: 0.8),
      const InkPoint(position: Offset(20, 36), pressure: 1.1),
    ]);
