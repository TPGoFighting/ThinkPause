import 'package:flutter/material.dart';

import '../application/writing_document_controller.dart';
import 'writing_canvas.dart';

/// The local writing shell. Native export and oracle coordination are layered
/// above this page after the document state and input boundaries are stable.
class WritingPage extends StatefulWidget {
  const WritingPage({super.key, this.controller, this.canvasExportBoundary});

  final WritingDocumentController? controller;
  final WritingCanvasExportBoundary? canvasExportBoundary;

  @override
  State<WritingPage> createState() => _WritingPageState();
}

class _WritingPageState extends State<WritingPage> {
  late WritingDocumentController _controller;
  late bool _ownsController;
  late WritingCanvasExportBoundary _canvasExportBoundary;

  @override
  void initState() {
    super.initState();
    _ownsController = widget.controller == null;
    _controller = widget.controller ?? WritingDocumentController();
    _canvasExportBoundary =
        widget.canvasExportBoundary ?? WritingCanvasExportBoundary();
  }

  @override
  void didUpdateWidget(covariant WritingPage oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.controller != widget.controller) {
      final previousController = _controller;
      final previouslyOwned = _ownsController;
      _ownsController = widget.controller == null;
      _controller = widget.controller ?? WritingDocumentController();
      if (previouslyOwned) previousController.dispose();
    }
    if (oldWidget.canvasExportBoundary != widget.canvasExportBoundary) {
      _canvasExportBoundary =
          widget.canvasExportBoundary ?? WritingCanvasExportBoundary();
    }
  }

  @override
  void dispose() {
    if (_ownsController) {
      _controller.dispose();
    } else {
      _controller.cancelClear();
    }
    super.dispose();
  }

  Future<void> _requestClear() async {
    final controller = _controller;
    final ownsController = _ownsController;
    controller.requestClear();
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        title: const Text('清空本页？'),
        content: const Text('这会移除当前页的所有手写内容。'),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(dialogContext, false),
            child: const Text('取消'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(dialogContext, true),
            child: const Text('清空'),
          ),
        ],
      ),
    );
    if (!mounted || !identical(_controller, controller)) {
      if (!ownsController) controller.cancelClear();
      return;
    }
    if (confirmed == true) {
      controller.confirmClear();
    } else {
      controller.cancelClear();
    }
  }

  String? _oracleStatus(OracleState state) => switch (state) {
        OracleState.idle => null,
        OracleState.thinking => '神谕思考中',
        OracleState.replying => '神谕在回信',
        OracleState.noResponse => '神谕暂时无回应',
      };

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: _controller,
      builder: (context, _) {
        final status = _oracleStatus(_controller.oracleState);
        final canArchive = _controller.userStrokes.isNotEmpty &&
            _controller.archiveState == ArchiveState.ready;
        return Scaffold(
          appBar: AppBar(
            title: const Text('ThinkPause'),
            actions: [
              TextButton.icon(
                onPressed: null,
                icon: const Icon(Icons.book_outlined),
                label: const Text('日记库'),
              ),
              TextButton.icon(
                onPressed: null,
                icon: const Icon(Icons.settings_outlined),
                label: const Text('设置'),
              ),
            ],
          ),
          body: Column(
            children: [
              Expanded(
                child: WritingCanvas(
                  exportBoundary: _canvasExportBoundary,
                  userStrokes: _controller.userStrokes,
                  replyStrokes: _controller.replyStrokes,
                  isEraser: _controller.isEraser,
                  onStrokeCompleted: _controller.addUserStroke,
                  onEraseUserStrokeIndices: _controller.eraseUserStrokes,
                ),
              ),
              if (status != null)
                Padding(
                  padding: const EdgeInsets.only(top: 8),
                  child: Semantics(
                    liveRegion: true,
                    child: Text(status),
                  ),
                ),
              SafeArea(
                top: false,
                child: Padding(
                  padding: const EdgeInsets.all(12),
                  child: Wrap(
                    alignment: WrapAlignment.end,
                    spacing: 8,
                    runSpacing: 8,
                    children: [
                      TextButton.icon(
                        onPressed:
                            _controller.canUndo ? _controller.undo : null,
                        icon: const Icon(Icons.undo),
                        label: const Text('撤销'),
                      ),
                      TextButton.icon(
                        onPressed: () =>
                            _controller.setEraser(!_controller.isEraser),
                        icon: Icon(
                          _controller.isEraser
                              ? Icons.edit_outlined
                              : Icons.auto_fix_high_outlined,
                        ),
                        label: const Text('橡皮'),
                      ),
                      TextButton.icon(
                        onPressed: canArchive ? _controller.markArchived : null,
                        icon: const Icon(Icons.archive_outlined),
                        label: Text(
                          _controller.archiveState == ArchiveState.archived
                              ? '已归档'
                              : '归档',
                        ),
                      ),
                      TextButton.icon(
                        onPressed: _controller.userStrokes.isNotEmpty
                            ? _requestClear
                            : null,
                        icon: const Icon(Icons.delete_outline),
                        label: const Text('清空'),
                      ),
                    ],
                  ),
                ),
              ),
            ],
          ),
        );
      },
    );
  }
}
