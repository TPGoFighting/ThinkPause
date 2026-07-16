# Flutter FFI Phase 1 — TDD Evidence

## Scope

This iteration follows [`phase-1-streaming-worker.md`](../migration/phase-1-streaming-worker.md). It adds an explicit HTTP configuration path, bounded polling events, cancellation boundaries, and page-scoped Flutter consent UI. External HTTP is not called by tests.

## RED / GREEN evidence

| Stage | Command | Result |
|---|---|---|
| RED | `cd riddle-core && cargo test ffi::tests --lib` | Failed as intended: event constants, active-turn state, receiver injection, and polling APIs were missing. |
| GREEN | `cd riddle-core && cargo test ffi::tests --lib` | Passed after implementing ordered thinking/text/completed events and active-turn protection. |
| RED | `cd riddle-core && cargo test oversized_model_text_becomes_a_small_stable_failure_event --lib` | Failed as intended: oversized text was exposed as a text payload. |
| GREEN | Same command | Passed after the 32 KiB response/event cap emitted `response_too_large`. |
| RED | `cd riddle-core && cargo test cancelling_an_active_turn_drops_future_events_and_allows_reconfiguration --lib` | Failed as intended: `tp_core_cancel` did not exist. |
| GREEN | Same command | Passed after cancellation cleared active turn and queued events. |
| Regression | `cd riddle-core && cargo test` | Passed: 40 tests. |

## Guarantees

| Guarantee | Test | Result |
|---|---|---|
| A second turn and configuration change are rejected while a turn is active. | `configuring_or_starting_a_second_turn_is_rejected_while_a_turn_is_active` | PASS |
| Polling emits thinking, text, then completion; insufficient capacity preserves the text event. | `polling_a_queued_stream_is_ordered_and_a_short_buffer_does_not_consume_text` | PASS |
| Oversized provider text becomes a small stable failure rather than an unbounded payload. | `oversized_model_text_becomes_a_small_stable_failure_event` | PASS |
| Cancellation drops future events and permits later reconfiguration. | `cancelling_an_active_turn_drops_future_events_and_allows_reconfiguration` | PASS |
| Disabled cloud configuration cannot allocate a turn from a valid PNG. | `ffi_contract::cloud_disabled_submission_rejects_a_valid_png_without_allocating_a_turn` | PASS |

## Verification gaps

No numeric coverage is reported because `cargo llvm-cov` is not installed. Flutter/Dart is unavailable, so Flutter code received static review only, not analyzer or widget-test verification. A future local HTTPS fixture must exercise the actual SSE request path without using a user key or page.

## Checkpoint and handoff

- RED evidence comes from the FFI event, cancellation, and oversized-response tests added before the implementation; they respectively failed for missing event APIs, a missing cancellation API, or an incorrect text event.
- GREEN checkpoint: `ae750cd feat: add consent-gated streaming FFI worker`.
- No real remote request was executed. Tests use neither API keys nor handwritten page content; the next stage should use a local HTTPS/SSE mock to verify network streaming, cancellation, and backpressure end to end.
