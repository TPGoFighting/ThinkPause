/// Explicit permission for cloud processing of the page currently being written.
///
/// This value is deliberately in-memory only. Platform-secure persistence and
/// per-provider configuration belong to a later migration phase.
enum CloudConsent {
  notGranted,
  granted;

  bool get allowsSubmission => this == CloudConsent.granted;
}
