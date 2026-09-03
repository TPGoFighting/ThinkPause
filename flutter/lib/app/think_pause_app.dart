import 'package:flutter/material.dart';

import '../features/writing/presentation/writing_page.dart';

/// The product shell deliberately owns no cloud configuration or credentials.
/// Secure platform storage and the Rust FFI implementation are added in later
/// migration phases.
class ThinkPauseApp extends StatelessWidget {
  const ThinkPauseApp({super.key});

  @override
  Widget build(BuildContext context) {
    const ink = Color(0xff28231f);
    const paper = Color(0xfffaf4e8);

    return MaterialApp(
      title: 'ThinkPause',
      theme: ThemeData(
        colorScheme: ColorScheme.fromSeed(
          seedColor: const Color(0xff725640),
          brightness: Brightness.light,
          surface: paper,
        ),
        scaffoldBackgroundColor: paper,
        appBarTheme: const AppBarTheme(
          backgroundColor: paper,
          foregroundColor: ink,
          elevation: 0,
        ),
        useMaterial3: true,
      ),
      home: const WritingPage(),
    );
  }
}
