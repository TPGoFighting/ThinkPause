# Phase 1 Local HTTPS/SSE Worker — TDD Evidence

## Source and scope

This follow-up derives its journeys from
[`phase-1-streaming-worker.md`](../migration/phase-1-streaming-worker.md),
specifically its request for a controllable local HTTPS fixture before any
real cloud integration. The fixture generates a new localhost certificate in
memory for every test and injects its trust root only into a test-only
`ureq::Agent`; no system trust store, API key, handwritten page, or external
network service is used.

## User journeys

- As a Flutter host, I can send a consented PNG to a trusted HTTPS endpoint
  and receive ordered streaming text without exposing the page outside the
  configured request.
- As a Flutter host, I receive a worker failure rather than a success event
  when the configured HTTPS endpoint returns an HTTP error.
- As a Flutter host that polls slowly, I do not lose streamed response text
  just because the native event channel is bounded.

## RED / GREEN evidence

| Stage | Command | Result |
|---|---|---|
| RED | `cd riddle-core && cargo test https_sse_streams_png_request_as_ordered_events --lib` | Failed as intended: `HttpOracle::from_config_with_agent` did not exist, so a local HTTPS fixture could not inject its ephemeral trust root. |
| GREEN | Same command | Passed after `HttpOracle` retained its production `ureq::Agent` and added a `#[cfg(test)]` constructor for the fixture-only agent. |
| Regression | `cd riddle-core && cargo test` | Passed: 46 tests (38 unit + 8 C ABI integration). |
| Legacy regression | `cd riddle-core && cargo test --features android-jni` | Passed: 47 tests (39 unit + 8 C ABI integration). |
| Release build | `cd riddle-core && cargo build --release` | Passed. |

## Guarantees

| # | What is guaranteed | Test | Type | Result |
|---:|---|---|---|---|
| 1 | A generated, trusted-only local HTTPS server receives the OpenAI-compatible POST path, fake Bearer key, streaming flag, and PNG data URI; two SSE messages become ordered ink events and `[DONE]` closes the worker. | `oracle::tests::https_sse_streams_png_request_as_ordered_events` | HTTPS/SSE integration | PASS |
| 2 | An HTTPS 503 produces a worker error and never a successful text event. The FFI exposes only the stable `request_failed` category to hosts. | `oracle::tests::https_http_failure_is_reported_to_the_worker_without_a_success_event`; `ffi::tests::worker_error_becomes_a_small_stable_failure_event` | HTTPS/SSE + unit | PASS |
| 3 | A bounded receiver preserves all 65 sentence events and receives no false completion before the worker has drained the stream. | `oracle::tests::https_sse_backpressure_preserves_every_event_from_a_bounded_receiver` | HTTPS/SSE integration | PASS |
| 4 | Cancelling an active C ABI turn drops pending events and allows configuration replacement. | `ffi::tests::cancelling_an_active_turn_drops_future_events_and_allows_reconfiguration` | unit | PASS |
| 5 | A connection that closes before its OpenAI `[DONE]` marker becomes `stream_incomplete`, rather than flushing partial prose as a completed response. | `oracle::tests::https_sse_truncation_is_reported_as_a_worker_error` | HTTPS/SSE integration | PASS |
| 6 | If the host cancels delivery, the worker stops after the first rejected event and does not parse later SSE frames. | `oracle::tests::stopped_event_sink_prevents_the_worker_from_parsing_later_sse_frames` | HTTPS/SSE integration | PASS |

## Known gaps

- The HTTPS fixture does not yet drive `tp_core_cancel` through an in-flight
  socket. The documented contract is still covered by the C ABI unit test:
  cancellation stops local delivery but cannot retract an already-uploaded
  page.
- `rustfmt`, `clippy`, `llvm-tools-preview`, and `cargo-llvm-cov` are now
  installed for the active toolchain. `rustfmt --check src/oracle.rs src/ffi.rs`
  passes; full-crate `cargo fmt --check` still reports pre-existing format
  differences outside this change set.
- Strict Clippy passes with the six pre-existing lint categories explicitly
  exempted. The full-crate coverage run reports 62.13% lines, below the 80%
  TDD threshold because untouched UI and drawing modules are largely untested.
- Flutter/Dart remains unavailable, so this does not replace Dart FFI or
  Android tablet integration testing.

## Checkpoint note

The completed RED/GREEN scope is intentionally kept separate from unrelated
working-tree changes and checkpointed as a focused Rust verification commit.
