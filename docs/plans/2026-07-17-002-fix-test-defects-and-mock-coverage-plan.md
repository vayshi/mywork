---
title: Fix Test Defects and Mock Coverage - Plan
date: 2026-07-17
type: fix
artifact_contract: ce-unified-plan/v1
artifact_readiness: implementation-ready
execution: code
product_contract_source: ce-plan-bootstrap
---

# Fix Test Defects and Mock Coverage

## Goal Capsule

- **Objective:** Run the project's full test suite, record any defects, and fix them so both frontend Vitest and Rust `cargo test` pass cleanly without stderr noise.
- **Authority hierarchy:** `.cursorrules` governs the stack and quality gates; existing test patterns in `src/**/*.test.{ts,tsx}` and `src-tauri/src/**/tests` define the conventions to follow.
- **Execution profile:** Small, bounded fix. Three implementation units: one frontend mock fix, one Rust test isolation fix, one verification pass.
- **Stop conditions:** Stop and report if running the tests surfaces a defect outside the two already identified, or if a fix would require changing product behavior beyond test-scope adjustments.
- **Tail ownership:** `ce-work` executes the fixes and returns verification evidence to LFG for review and shipping.

---

## Product Contract

### Problem Frame

A full test run on `F:/mywork/personal-os` currently surfaces two defects:

1. **Frontend mock incompleteness:** `src/modules/dashboard/DashboardModule.test.tsx` mocks `@/services/tauri` but omits `wikiGetIndex`. `InspirationWidget.tsx` calls `wikiGetIndex` during mount, so Vitest prints a `No "wikiGetIndex" export is defined on the mock` error to stderr even though the test file itself passes.
2. **Rust end-to-end test coupled to external AI CLI:** `src-tauri/src/wiki/ingest.rs::tests::test_ingest_source_end_to_end_with_ai` calls `first_available_provider()` and runs the real `claude` CLI. In environments where the CLI exists but returns non-JSON output, the test panics with `Failed to parse AI output as JSON`, failing the entire `cargo test --lib` run.

Both defects are test-infrastructure problems, not product-behavior bugs, but they break the "tests pass cleanly" quality gate defined in `.cursorrules`.

### Requirements

- R1. The frontend test suite runs without Vitest stderr errors caused by incomplete mocks.
- R2. The Rust test suite passes without relying on an externally installed AI CLI returning valid JSON.
- R3. Any skipped or refactored test must still provide confidence that the production code path works (prefer deterministic unit tests over non-deterministic external CLI calls).
- R4. The existing test counts and pass rates documented in `docs/test-coverage-inventory.md` remain accurate or are updated if tests are removed.

### Scope Boundaries

- **In scope:** Fixing the two identified test defects and updating the coverage inventory if tests are materially changed.
- **Deferred:** Adding new feature tests for previously untested modules (e.g., `ProjectsModule`, `SkillsModule`) is valuable but outside this fix; it belongs to a follow-up coverage expansion plan.

---

## Planning Contract

### Key Technical Decisions

- KTD1. **Mock completeness over conditional loading.** Rather than lazy-loading `InspirationWidget` only in non-test environments, complete the `DashboardModule.test.tsx` mock so the widget can mount during tests. This keeps the test closer to real usage and follows the existing mock pattern in the repo.
- KTD2. **Replace external-CLI E2E test with deterministic unit tests.** The `test_ingest_source_end_to_end_with_ai` test is inherently flaky because it depends on a CLI binary and network/account state. Refactor it to test the ingest pipeline stages (`read_source`, `build_prompt`, `parse_ai_output`, `write_generated_page`) with a deterministic in-memory provider or direct function calls. If a true E2E smoke is still desired, gate it behind an opt-in environment variable so it does not run in default `cargo test`.
- KTD3. **Preserve existing error-handling contracts.** Do not weaken production error paths to make tests pass; only change test setup or replace non-deterministic assertions.

### Assumptions

- The `claude` CLI is installed on the developer machine but may not be authenticated or may not return the JSON the test expects, which is why the E2E test fails.
- `npm run test` and `cargo test --lib` are the canonical test commands defined by `package.json` and `.cursorrules`.

---

## Implementation Units

### U1. Complete the `DashboardModule` service mock

- **Goal:** Eliminate the Vitest stderr error caused by the missing `wikiGetIndex` export in `DashboardModule.test.tsx`.
- **Requirements:** R1.
- **Dependencies:** None.
- **Files:**
  - `src/modules/dashboard/DashboardModule.test.tsx`
- **Approach:** Add `wikiGetIndex` to the `vi.mock('@/services/tauri', ...)` factory so it returns a resolved value matching the `WikiIndex` shape expected by `InspirationWidget`. Review the widget for any other `tauri.ts` imports (e.g., `readTextFile`, `writeTextFile`, `createDirectory`) and stub them as no-ops if they are invoked during mount.
- **Patterns to follow:** Existing factory mocks in the same file (`getDashboardSections`, `getDashboardCards`, etc.).
- **Test scenarios:**
  - Happy path: `DashboardModule.test.tsx` runs without Vitest logging a mock-missing error.
  - Edge case: The mock returns an object with `wiki_root` set to a safe dummy path so `createDirectory` and `readTextFile` calls inside the widget resolve or fail silently.
- **Verification:** Run `npm run test -- src/modules/dashboard/DashboardModule.test.tsx` and confirm zero stderr warnings.

### U2. Isolate the wiki ingest end-to-end test from external AI CLI

- **Goal:** Make `cargo test --lib` pass deterministically without requiring an authenticated external AI CLI.
- **Requirements:** R2, R3.
- **Dependencies:** None.
- **Files:**
  - `src-tauri/src/wiki/ingest.rs`
- **Approach:** Refactor `test_ingest_source_end_to_end_with_ai` into one of the following safe shapes (choose whichever requires the least production change):
  1. Split the test into focused unit tests that exercise `build_ingest_prompt`, `parse_ai_output_*`, `sanitize_subdir`, `sanitize_filename`, and `write_generated_page` with deterministic inputs. Delete the CLI-coupled E2E test.
  2. Keep a smoke test but inject a test-only `AiProvider` that returns a canned JSON response, bypassing `first_available_provider()`.
  3. Gate the existing E2E test behind an opt-in environment variable (e.g., `PERSONAL_OS_WIKI_INGEST_E2E=1`) and make the default test run skip it cleanly.
  The preferred path is (1) or (2) because they keep the default test suite deterministic.
- **Patterns to follow:** Existing unit tests in `src-tauri/src/wiki/ingest.rs` for `parse_ai_output`, `sanitize_filename`, etc.
- **Test scenarios:**
  - Happy path: A canned AI response is parsed and a wiki page file plus `log.md` entry are created.
  - Error path: Malformed AI output returns the expected error string instead of panicking.
  - Edge case: Empty source directory returns an empty result or appropriate error.
- **Verification:** Run `cd src-tauri && cargo test --lib` and confirm all tests pass.

### U3. Full test-suite verification and coverage inventory update

- **Goal:** Confirm both frontend and Rust test suites pass cleanly after U1 and U2, and keep the coverage inventory accurate.
- **Requirements:** R4.
- **Dependencies:** U1, U2.
- **Files:**
  - `docs/test-coverage-inventory.md` (if test counts change)
- **Approach:** Run the full `npm run test` and `cargo test --lib` commands. If the Rust test count changes because the E2E test was removed or split, update the inventory summary table and the Rust tested-modules table. Do not change untested-file lists unless new tests were added.
- **Test scenarios:**
  - Integration: All 15 frontend test files pass with zero stderr errors.
  - Integration: All Rust library tests pass with zero failures.
- **Verification:** Capture the final test output summaries and include them in the `ce-work` return as `verification_evidence`.

---

## Verification Contract

| Command | Purpose | Success signal |
|---|---|---|
| `npm run test` | Frontend Vitest suite | `Tests  N passed` with no stderr mock errors |
| `cd src-tauri && cargo test --lib` | Rust library tests | `test result: ok` with 0 failed |
| `npx tsc --noEmit` | TypeScript type check | Zero errors |
| `cd src-tauri && cargo fmt --check` | Rust formatting | Zero formatting diffs |
| `cd src-tauri && cargo clippy` | Rust lint | Zero warnings |

The last three gates come directly from `.cursorrules` and must pass before the work is considered complete.

---

## Definition of Done

- U1 is done when `DashboardModule.test.tsx` runs without Vitest stderr warnings about missing mock exports.
- U2 is done when `cargo test --lib` passes without the `test_ingest_source_end_to_end_with_ai` failure and without requiring an external AI CLI.
- U3 is done when both full test commands pass, type/check/format/clippy gates pass, and any test-count changes are reflected in `docs/test-coverage-inventory.md`.
- Global done: The diff contains only test-infrastructure changes; no production behavior is weakened; abandoned attempts are removed from the working tree.
