import 'dart:typed_data';

/// Events exposed by the Rust C ABI.
///
/// It intentionally has no callbacks into Dart: the binding polls Rust for
/// events to keep native thread ownership and lifetimes explicit.
enum CoreEventKind {
  idle,
  submitted,
  thinking,
  textDelta,
  replyStrokes,
  completed,
  failed,
}

/// A logical point in the Rust core's resolution-independent coordinate space.
class ReplyPoint {
  const ReplyPoint({
    required this.x,
    required this.y,
    required this.pressure,
  });

  final double x;
  final double y;
  final double pressure;
}

/// One continuous reply path. The Flutter renderer converts these into paint
/// commands rather than receiving a full raster frame across FFI.
class ReplyStroke {
  const ReplyStroke({required this.points, required this.width});

  final List<ReplyPoint> points;
  final double width;
}

/// A single event returned by `tp_core_poll_event`.
class CoreEvent {
  const CoreEvent({
    required this.turnId,
    required this.kind,
    this.text,
    this.strokes = const [],
    this.errorCode,
  });

  /// Native turn identifier. Events from older turns must be ignored.
  final int turnId;

  /// Backward-compatible alias retained while consumers migrate to [turnId].
  @Deprecated('Use turnId; this field was never an event sequence.')
  int get sequence => turnId;
  final CoreEventKind kind;
  final String? text;
  final List<ReplyStroke> strokes;

  /// A stable, non-sensitive error category (never an API response body).
  final String? errorCode;
}

/// Page input sent to the native core only after the host has verified consent.
///
/// `pngBytes` must never be logged or persisted by this protocol layer.
class PageSubmission {
  const PageSubmission({
    required this.pngBytes,
    required this.logicalWidth,
    required this.logicalHeight,
  });

  final Uint8List pngBytes;
  final double logicalWidth;
  final double logicalHeight;
}

/// Cloud configuration copied synchronously into the opaque Rust session.
///
/// The value is never logged, stored, or transmitted by the Flutter binding;
/// the host must obtain it from secure platform storage and must only supply it
/// after the user has opted into cloud processing.
class CoreConfiguration {
  const CoreConfiguration({
    required this.cloudEnabled,
    required this.baseUrl,
    required this.apiKey,
    required this.model,
    required this.replyLanguage,
    required this.replyLength,
  });

  final bool cloudEnabled;
  final String baseUrl;
  final String apiKey;
  final String model;
  final String replyLanguage;
  final String replyLength;
}
