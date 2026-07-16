import 'dart:async';

import 'core_event.dart';
import 'riddle_core_ffi.dart';

/// Boundary used by Flutter features and implemented by the polling C ABI.
abstract interface class ThinkPauseCore {
  /// Creates the isolate-confined native handle with copied configuration.
  Future<void> create(CoreConfiguration configuration);

  /// Replaces the configuration for this core instance without global state.
  Future<void> configure(CoreConfiguration configuration);

  /// The host must enforce explicit, revocable cloud consent before this call.
  Future<int> submitPage(PageSubmission submission);

  /// Stops delivering events for one submitted page. It cannot retract data
  /// that a confirmed request has already transmitted to a cloud provider.
  Future<void> cancel(int turnId);

  /// Polling avoids Rust callbacks on arbitrary native threads.
  Future<CoreEvent?> pollEvent();

  Future<void> dispose();
}

/// Safe local placeholder while the native ABI does not exist.
class UnavailableThinkPauseCore implements ThinkPauseCore {
  @override
  Future<void> create(CoreConfiguration configuration) {
    return Future<void>.error(
      UnsupportedError('The ThinkPause native core is not linked yet.'),
    );
  }

  @override
  Future<void> configure(CoreConfiguration configuration) {
    return Future<void>.error(
      UnsupportedError('The ThinkPause native core is not linked yet.'),
    );
  }

  @override
  Future<void> cancel(int turnId) {
    return Future<void>.error(
      UnsupportedError('The ThinkPause native core is not linked yet.'),
    );
  }

  @override
  Future<void> dispose() async {}

  @override
  Future<CoreEvent?> pollEvent() async => const CoreEvent(
        turnId: 0,
        kind: CoreEventKind.idle,
      );

  @override
  Future<int> submitPage(PageSubmission submission) {
    return Future<int>.error(
      UnsupportedError('The ThinkPause native core is not linked yet.'),
    );
  }
}

/// Opens the Phase 0 Rust C ABI. This method does not configure cloud access,
/// send a request, or start polling; callers must explicitly do those things.
RiddleCoreFfi openThinkPauseCore({String? libraryPath}) =>
    RiddleCoreFfi.open(libraryPath: libraryPath);
