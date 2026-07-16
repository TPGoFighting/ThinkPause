# Flutter FFI Foundation — TDD Evidence

## Source and scope

The journeys below were derived from
[`FLUTTER_MIGRATION_PLAN.md`](../../FLUTTER_MIGRATION_PLAN.md). This iteration
implements Phase 0's safe ABI foundation and a Flutter-only writing shell. It
does not yet send model requests, store credentials, or migrate journals.

## User journeys

1. As a Flutter host, I can create an independent native core session from
   copied configuration so one page cannot mutate another page's state.
2. As a privacy-conscious writer, invalid cloud credentials or malformed page
   bytes are rejected before a request can begin.
3. As a Flutter renderer, I can poll native state without receiving full pixel
   frames or accepting callbacks from arbitrary native threads.

## RED / GREEN evidence

| Stage | Command | Result |
|---|---|---|
| RED | `cd riddle-core && cargo test --test ffi_contract` | Failed as intended: `could not find ffi in riddle_core`. |
| GREEN | `cd riddle-core && cargo test --test ffi_contract` | Passed: 4 FFI contract tests. |
| RED | `cd riddle-core && cargo test --test ffi_contract` | Failed as intended after review: Phase-0 `NOT_READY` status was not yet defined. |
| GREEN | `cd riddle-core && cargo test --test ffi_contract` | Passed: 7 FFI contract tests, including PNG decoding and no-false-success rules. |
| RED | `cd riddle-core && cargo test --test ffi_contract` | Failed as intended: a truncated PNG with a valid header was accepted. |
| GREEN | `cd riddle-core && cargo test --test ffi_contract` | Passed: 8 FFI contract tests after full-frame decode and IEND validation. |
| Regression | `cd riddle-core && cargo test` | Passed: 35 tests total (27 unit + 8 integration). |

## Test guarantees

| # | What is guaranteed | Test target | Type | Result |
|---|---|---|---|---|
| 1 | Two created opaque handles have independent lifecycles and accept explicit configuration replacement. | `ffi_contract::opaque_instances_have_independent_create_configure_destroy_lifecycles` | integration | PASS |
| 2 | Cloud-enabled configuration without an API key is rejected without returning a usable handle. | `ffi_contract::cloud_configuration_rejects_missing_required_fields_without_allocating_a_handle` | integration | PASS |
| 3 | Empty or non-PNG host data cannot allocate a turn or start later work. | `ffi_contract::png_submission_rejects_empty_and_malformed_host_bytes_before_starting_a_turn` | integration | PASS |
| 4 | An idle, cloud-disabled core has no event or payload allocation. | `ffi_contract::polling_an_idle_instance_returns_no_event_without_allocating_a_payload` | integration | PASS |
| 5 | A PNG signature without valid PNG metadata is rejected and clears stale output state. | `ffi_contract::png_submission_rejects_a_signature_without_a_valid_png_payload` | integration | PASS |
| 6 | Until the explicit-config model worker exists, valid pages return `NOT_READY` rather than a false submitted response. | `ffi_contract::phase_zero_reports_not_ready_instead_of_a_false_success_for_valid_pngs` | integration | PASS |
| 7 | An invalid handle cannot leave an old turn ID available to the caller. | `ffi_contract::invalid_handle_submission_clears_a_stale_turn_id` | integration | PASS |
| 8 | A page with a valid PNG header but truncated image trailer is rejected. | `ffi_contract::png_submission_rejects_truncated_image_data_after_a_valid_header` | integration | PASS |

## Coverage and known gaps

`cargo llvm-cov` is not available in the current Rust toolchain, so a numeric
coverage result is not claimed. `rustfmt` and `clippy` components are also not
installed; `cargo test` is the completed Rust verification. Flutter/Dart is
not installed on this machine, so `flutter analyze` and widget tests are
deferred. The next iteration must add the explicit-config model worker, C ABI
event/buffer tests, Flutter FFI unit tests, and Android/iPad end-to-end
handwriting tests.

## Checkpoints

- RED checkpoint: `7eaafdf test: add FFI contract reproducer`
- GREEN checkpoint: recorded after this document's verification in the
  implementation commit.
