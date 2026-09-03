# ThinkPause Flutter foundation

This directory is the beginning of Phase 1 in `../FLUTTER_MIGRATION_PLAN.md`.
It intentionally contains no model configuration, API key handling, network
client, or journaling persistence. Handwriting, page images, and model replies
are sensitive user data and must stay local unless a future consent feature
has verified opt-in.

## What is present

- A minimal Flutter application shell with visible, Chinese-labelled controls.
- A `Listener` + `CustomPainter` handwriting surface that collects pressure
  samples locally and offers undo/clear controls.
- A `dart:ffi` adapter for the Phase 0 polling C ABI (`tp_core_create`,
  `tp_core_configure`, `tp_core_submit_png`, `tp_core_poll_event`, and
  `tp_core_cancel`, `tp_core_destroy`). It transfers compact state/text events,
  never pixel frames. The Rust worker accepts only an explicit per-session
  cloud configuration and a page submitted after the host has verified
  page-scoped consent.
- An unavailable-core fallback so app features can still be built when the
  Rust library is absent.

## Deliberately deferred

- Generated Flutter platform folders: create them with `flutter create .`
  after selecting the Android/iOS/macOS targets. Do not overwrite `lib/`.
- Secure storage, encrypted journal migration, PNG export, erasing, reply
  stroke animation, and wiring the consent panel to a configured core.

## Local verification

Flutter and Dart were not available on this machine when this foundation was
created, so no dependency fetch, formatter, analyzer, or widget test was run.
Once the Flutter SDK is installed, run from this directory:

```sh
flutter pub get
flutter analyze
flutter test
flutter run
```

The Rust build must package the `riddle_core` dynamic library for the target
(`libriddle_core.so`, `libriddle_core.dylib`, or `riddle_core.dll`). On iOS,
link the static library so its exported symbols are visible to
`DynamicLibrary.process()`.
