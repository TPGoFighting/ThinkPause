import '../../../core/ffi/core_event.dart';
import '../../cloud_consent/domain/cloud_consent.dart';

/// The non-persistent decision that permits one automatic oracle submission.
///
/// A granted value contains only the current in-memory configuration. Callers
/// must obtain custom credentials from secure platform storage and must never
/// log this object or persist it with a journal page.
class OracleAccess {
  const OracleAccess.denied({this.version = 0})
      : consent = CloudConsent.notGranted,
        configuration = null;

  const OracleAccess.granted(CoreConfiguration this.configuration,
      {this.version = 0})
      : consent = CloudConsent.granted;

  final CloudConsent consent;
  final CoreConfiguration? configuration;

  /// Changes whenever consent or the configured provider changes.
  ///
  /// A repository must increment this value before exposing a replacement
  /// provider configuration or a revoked decision.
  final int version;

  bool get allowsSubmission =>
      consent.allowsSubmission && configuration?.cloudEnabled == true;
}

/// Supplies the current explicit consent and non-sensitive submission shape.
///
/// The production implementation will bind this to the onboarding and secure
/// settings flow; this boundary keeps document and FFI code unaware of where
/// consent or credentials are stored.
abstract interface class OracleAccessRepository {
  Future<OracleAccess> currentAccess();

  /// Emits a replacement snapshot after consent or provider configuration has
  /// changed. Producers update [currentAccess] first and increase
  /// [OracleAccess.version] for every replacement. The stream stays open for
  /// the repository lifetime; an error or close is treated as unsafe access.
  Stream<OracleAccess> get changes;
}
