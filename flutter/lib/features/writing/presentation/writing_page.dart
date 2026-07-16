import 'package:flutter/material.dart';

import 'writing_canvas.dart';

class WritingPage extends StatelessWidget {
  const WritingPage({super.key});

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(
        title: const Text('ThinkPause'),
        actions: [
          TextButton.icon(
            onPressed: () {},
            icon: const Icon(Icons.book_outlined),
            label: const Text('日记库'),
          ),
          TextButton.icon(
            onPressed: () {},
            icon: const Icon(Icons.settings_outlined),
            label: const Text('设置'),
          ),
        ],
      ),
      body: const WritingCanvas(strokes: []),
    );
  }
}
