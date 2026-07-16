// coverage:ignore-file
//
// This platform ABI adapter is exercised by the Rust FFI suite until a native
// Flutter test fixture is available. Flutter unit tests cover the host-facing
// ThinkPauseCore contract with fakes instead of loading a device library.
import 'dart:convert';
import 'dart:ffi';
import 'dart:io';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

import 'core_event.dart';
import 'think_pause_core.dart';

const _apiVersion = 1;

const _statusOk = 0;
const _statusInvalidArgument = 1;
const _statusNoEvent = 2;
const _statusBufferTooSmall = 3;
const _statusCloudDisabled = 4;
const _statusInternalError = 5;
const _statusNotReady = 6;
const _statusTurnActive = 7;

const _eventThinking = 1;
const _eventText = 2;
const _eventCompleted = 3;
const _eventFailed = 4;
const _maxEventPayloadBytes = 32 * 1024;

final class _TpCoreHandle extends Opaque {}

final class _TpByteSlice extends Struct {
  external Pointer<Uint8> ptr;

  @IntPtr()
  external int len;
}

final class _TpCoreConfig extends Struct {
  @Uint32()
  external int apiVersion;

  @Uint8()
  external int cloudEnabled;

  external _TpByteSlice baseUrl;
  external _TpByteSlice apiKey;
  external _TpByteSlice model;
  external _TpByteSlice replyLanguage;
  external _TpByteSlice replyLength;
}

final class _TpCoreEvent extends Struct {
  @Uint32()
  external int kind;

  @Uint64()
  external int turnId;

  @IntPtr()
  external int payloadLen;
}

typedef _CreateNative = Int32 Function(
  Pointer<_TpCoreConfig> config,
  Pointer<Pointer<_TpCoreHandle>> outHandle,
);
typedef _CreateDart = int Function(
  Pointer<_TpCoreConfig> config,
  Pointer<Pointer<_TpCoreHandle>> outHandle,
);

typedef _ConfigureNative = Int32 Function(
  Pointer<_TpCoreHandle> handle,
  Pointer<_TpCoreConfig> config,
);
typedef _ConfigureDart = int Function(
  Pointer<_TpCoreHandle> handle,
  Pointer<_TpCoreConfig> config,
);

typedef _SubmitPngNative = Int32 Function(
  Pointer<_TpCoreHandle> handle,
  Pointer<Uint8> png,
  IntPtr pngLength,
  Pointer<Uint64> outTurnId,
);
typedef _SubmitPngDart = int Function(
  Pointer<_TpCoreHandle> handle,
  Pointer<Uint8> png,
  int pngLength,
  Pointer<Uint64> outTurnId,
);

typedef _PollEventNative = Int32 Function(
  Pointer<_TpCoreHandle> handle,
  Pointer<_TpCoreEvent> event,
  Pointer<Uint8> payload,
  IntPtr payloadCapacity,
  Pointer<IntPtr> requiredPayloadLength,
);
typedef _PollEventDart = int Function(
  Pointer<_TpCoreHandle> handle,
  Pointer<_TpCoreEvent> event,
  Pointer<Uint8> payload,
  int payloadCapacity,
  Pointer<IntPtr> requiredPayloadLength,
);

typedef _DestroyNative = Int32 Function(Pointer<_TpCoreHandle> handle);
typedef _DestroyDart = int Function(Pointer<_TpCoreHandle> handle);

typedef _CancelNative = Int32 Function(
  Pointer<_TpCoreHandle> handle,
  Uint64 turnId,
);
typedef _CancelDart = int Function(Pointer<_TpCoreHandle> handle, int turnId);

/// A non-sensitive category emitted when the Rust C ABI rejects a request.
class ThinkPauseCoreException implements Exception {
  const ThinkPauseCoreException(this.code);

  final String code;

  @override
  String toString() => 'ThinkPauseCoreException($code)';
}

/// Concrete polling-based binding for `riddle-core/src/ffi.rs`.
///
/// A core instance is isolate-confined: invoke it from one Dart isolate and
/// call [dispose] exactly once. The C ABI copies config and PNG bytes before
/// each call returns, so temporary native allocations are released promptly.
class RiddleCoreFfi implements ThinkPauseCore {
  RiddleCoreFfi._(
    this._create,
    this._configure,
    this._submitPng,
    this._pollEvent,
    this._cancel,
    this._destroy,
  );

  factory RiddleCoreFfi.open({String? libraryPath}) {
    final library = _openLibrary(libraryPath);
    return RiddleCoreFfi._(
      library.lookupFunction<_CreateNative, _CreateDart>('tp_core_create'),
      library.lookupFunction<_ConfigureNative, _ConfigureDart>(
        'tp_core_configure',
      ),
      library.lookupFunction<_SubmitPngNative, _SubmitPngDart>(
        'tp_core_submit_png',
      ),
      library.lookupFunction<_PollEventNative, _PollEventDart>(
        'tp_core_poll_event',
      ),
      library.lookupFunction<_CancelNative, _CancelDart>('tp_core_cancel'),
      library.lookupFunction<_DestroyNative, _DestroyDart>('tp_core_destroy'),
    );
  }

  final _CreateDart _create;
  final _ConfigureDart _configure;
  final _SubmitPngDart _submitPng;
  final _PollEventDart _pollEvent;
  final _CancelDart _cancel;
  final _DestroyDart _destroy;
  Pointer<_TpCoreHandle>? _handle;

  /// Creates an opaque native session and synchronously copies [configuration].
  @override
  Future<void> create(CoreConfiguration configuration) async {
    _assertNotDisposed();
    if (_handle != null) {
      throw const ThinkPauseCoreException('already_created');
    }
    using((arena) {
      final config = _encodeConfig(arena, configuration);
      final outHandle = arena<Pointer<_TpCoreHandle>>();
      final status = _create(config, outHandle);
      _checkStatus(status);
      final handle = outHandle.value;
      if (handle == nullptr) {
        throw const ThinkPauseCoreException('missing_handle');
      }
      _handle = handle;
    });
  }

  @override
  Future<void> configure(CoreConfiguration configuration) async {
    final handle = _requireHandle();
    using((arena) {
      final config = _encodeConfig(arena, configuration);
      _checkStatus(_configure(handle, config));
    });
  }

  @override
  Future<int> submitPage(PageSubmission submission) async {
    final handle = _requireHandle();
    if (submission.pngBytes.isEmpty) {
      throw const ThinkPauseCoreException('invalid_argument');
    }
    return using((arena) {
      final png = arena<Uint8>(submission.pngBytes.length);
      png
          .asTypedList(submission.pngBytes.length)
          .setAll(0, submission.pngBytes);
      final turnId = arena<Uint64>();
      _checkStatus(_submitPng(handle, png, submission.pngBytes.length, turnId));
      return turnId.value;
    });
  }

  @override
  Future<void> cancel(int turnId) async {
    final handle = _requireHandle();
    _checkStatus(_cancel(handle, turnId));
  }

  @override
  Future<CoreEvent?> pollEvent() async {
    final handle = _requireHandle();
    return using((arena) {
      final event = arena<_TpCoreEvent>();
      final requiredPayloadLength = arena<IntPtr>();
      var status = _pollEvent(handle, event, nullptr, 0, requiredPayloadLength);
      if (status == _statusNoEvent) return null;

      Pointer<Uint8> payload = nullptr;
      if (status == _statusBufferTooSmall) {
        final length = requiredPayloadLength.value;
        if (length <= 0 || length > _maxEventPayloadBytes) {
          throw const ThinkPauseCoreException('invalid_payload_length');
        }
        payload = arena<Uint8>(length);
        status =
            _pollEvent(handle, event, payload, length, requiredPayloadLength);
      }
      _checkStatus(status);

      final payloadBytes = event.ref.payloadLen == 0
          ? Uint8List(0)
          : Uint8List.fromList(payload.asTypedList(event.ref.payloadLen));
      return CoreEvent(
        turnId: event.ref.turnId,
        kind: _eventKind(event.ref.kind),
        text: event.ref.kind == _eventText && payloadBytes.isNotEmpty
            ? utf8.decode(payloadBytes)
            : null,
        errorCode: event.ref.kind == _eventFailed && payloadBytes.isNotEmpty
            ? utf8.decode(payloadBytes)
            : null,
      );
    });
  }

  @override
  Future<void> dispose() async {
    final handle = _handle;
    if (handle == null) {
      _wasDisposed = true;
      return;
    }
    _handle = null;
    _wasDisposed = true;
    _checkStatus(_destroy(handle));
  }

  Pointer<_TpCoreHandle> _requireHandle() {
    _assertNotDisposed();
    final handle = _handle;
    if (handle == null) {
      throw const ThinkPauseCoreException('not_created');
    }
    return handle;
  }

  void _assertNotDisposed() {
    if (_disposed) {
      throw const ThinkPauseCoreException('disposed');
    }
  }

  bool get _disposed => _handle == null && _wasDisposed;
  bool _wasDisposed = false;

  static Pointer<_TpCoreConfig> _encodeConfig(
    Arena arena,
    CoreConfiguration configuration,
  ) {
    final config = arena<_TpCoreConfig>();
    config.ref
      ..apiVersion = _apiVersion
      ..cloudEnabled = configuration.cloudEnabled ? 1 : 0;
    _writeBytes(config.ref.baseUrl, arena, configuration.baseUrl);
    _writeBytes(config.ref.apiKey, arena, configuration.apiKey);
    _writeBytes(config.ref.model, arena, configuration.model);
    _writeBytes(config.ref.replyLanguage, arena, configuration.replyLanguage);
    _writeBytes(config.ref.replyLength, arena, configuration.replyLength);
    return config;
  }

  static void _writeBytes(_TpByteSlice slice, Arena arena, String value) {
    final bytes = utf8.encode(value);
    if (bytes.isEmpty) {
      slice
        ..ptr = nullptr
        ..len = 0;
      return;
    }
    final pointer = arena<Uint8>(bytes.length);
    pointer.asTypedList(bytes.length).setAll(0, bytes);
    slice
      ..ptr = pointer
      ..len = bytes.length;
  }

  static CoreEventKind _eventKind(int kind) => switch (kind) {
        _eventThinking => CoreEventKind.thinking,
        _eventText => CoreEventKind.textDelta,
        _eventCompleted => CoreEventKind.completed,
        _eventFailed => CoreEventKind.failed,
        _ => CoreEventKind.failed,
      };

  static void _checkStatus(int status) {
    if (status == _statusOk) return;
    switch (status) {
      case _statusInvalidArgument:
        throw const ThinkPauseCoreException(
          'invalid_argument',
        );
      case _statusCloudDisabled:
        throw const ThinkPauseCoreException(
          'cloud_disabled',
        );
      case _statusInternalError:
        throw const ThinkPauseCoreException(
          'internal_error',
        );
      case _statusNotReady:
        throw const ThinkPauseCoreException('not_ready');
      case _statusTurnActive:
        throw const ThinkPauseCoreException('turn_active');
      case _statusNoEvent:
        throw const ThinkPauseCoreException('unexpected_no_event');
      case _statusBufferTooSmall:
        throw const ThinkPauseCoreException('unexpected_buffer_too_small');
      default:
        throw const ThinkPauseCoreException('unknown_status');
    }
  }

  static DynamicLibrary _openLibrary(String? libraryPath) {
    if (libraryPath != null) return DynamicLibrary.open(libraryPath);
    if (Platform.isIOS) return DynamicLibrary.process();
    if (Platform.isWindows) return DynamicLibrary.open('riddle_core.dll');
    if (Platform.isMacOS) return DynamicLibrary.open('libriddle_core.dylib');
    return DynamicLibrary.open('libriddle_core.so');
  }
}
