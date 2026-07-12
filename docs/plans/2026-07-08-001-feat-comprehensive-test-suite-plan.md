---
title: Comprehensive Test Suite and Results Reporting
date: 2026-07-08
artifact_contract: ce-unified-plan/v1
artifact_readiness: implementation-ready
execution: code
product_contract_source: ce-plan-bootstrap
---

# Comprehensive Test Suite and Results Reporting

## Goal Capsule

Establish a repeatable, automated testing baseline for the Personal OS Tauri desktop app and produce a structured test-results report. The work expands coverage for the most critical frontend and Rust backend surfaces, adds a report generator that aggregates Vitest and Cargo results, and lands the report in `docs/test-reports/`.

## Problem Frame

Personal OS currently has a small but green test suite (33 Vitest tests, 23 Cargo tests). However, coverage is uneven: most React modules, hooks, and nearly all Tauri command modules lack direct tests. The project also has no single artifact that summarizes test health for reviewers or release checklists. This makes it hard to know whether a release is genuinely safe beyond "CI passed."

## Requirements

- **R1.** Inventory existing tests and identify the highest-value coverage gaps across frontend and backend.
- **R2.** Add frontend unit tests for at least the four most critical user-facing modules: Projects, Dashboard, Skills, and Concierge.
- **R3.** Add Rust unit tests for the most-used command groups: projects/tasks, skills, bookmarks, and dashboard.
- **R4.** Provide a test-results report generator that runs `npx vitest run --reporter=json`, `cargo test --manifest-path src-tauri/Cargo.toml --lib --message-format=json`, and emits a markdown summary.
- **R5.** Run the full suite after changes and write the final report to `docs/test-reports/YYYY-MM-DD-test-results.md`.
- **R6.** Keep CI green: existing tests must still pass, and new tests must run in the existing GitHub Actions workflow.

## Key Technical Decisions

- **KTD1. Frontend tests mock `@/services/tauri`.** Components and hooks must not require a real Tauri runtime. The existing `ProjectList.test.tsx` pattern of mocking the service layer is the standard to follow.
- **KTD2. Rust tests use `Connection::open_in_memory()` plus `db::init_database`.** This gives each test an isolated SQLite instance and avoids file-system state. The pattern already exists in `src-tauri/src/db.rs`.
- **KTD3. Command tests construct `AppState` manually.** Because commands take `tauri::State<AppState>`, tests need a helper that builds an `AppState` from an in-memory connection and returns a `State` wrapper. A small test helper in `src-tauri/src/commands/mod.rs` keeps this reusable.
- **KTD4. Report generator is a Node script, not a Rust binary.** It is easier to parse JSON from both Vitest and Cargo in Node and render Markdown. The script runs after the test commands and is invoked via `npm run test:report`.
- **KTD5. Scope is bounded to unit + lightweight integration tests.** Full Tauri end-to-end tests with WebView are out of scope because they require a running desktop runtime and dramatically increase CI time.

## Implementation Units

### U1. Audit existing test coverage

- **Goal:** Produce a concise inventory of what is already tested and what is missing so the rest of the work targets the highest-value gaps.
- **Requirements:** R1
- **Dependencies:** None
- **Files:**
  - `scripts/audit-coverage.ts` (new)
  - `docs/test-coverage-inventory.md` (new)
- **Approach:** Scan `src/**/*.test.{ts,tsx}` and `src-tauri/src/**/*.rs` for `#[cfg(test)]` / `#[test]`. Count testable files vs. tested files per module/domain. Do not instrument code coverage percentages; focus on presence/absence of tests per feature area.
- **Test scenarios:**
  - Happy path: script runs without errors and emits the inventory markdown.
  - Edge case: no new test files yet; script still lists source files as uncovered.
- **Verification:** `npx tsx scripts/audit-coverage.ts` produces `docs/test-coverage-inventory.md` and exits 0.

### U2. Expand frontend unit tests for critical modules

- **Goal:** Add tests for the highest-value React surfaces that currently have none.
- **Requirements:** R2
- **Dependencies:** U1
- **Files:**
  - `src/modules/projects/ProjectDetail.test.tsx` (new)
  - `src/modules/projects/BacklogView.test.tsx` (new)
  - `src/modules/dashboard/DashboardModule.test.tsx` (new)
  - `src/modules/skills/SkillsModule.test.tsx` (new)
  - `src/modules/concierge/ConciergeModule.test.tsx` (new)
  - `src/hooks/useCmdK.test.ts` (new)
- **Approach:** Mirror the mocking strategy from `ProjectList.test.tsx`: mock `@/services/tauri` and the Notify provider wrapper. Test render states, empty states, user interactions (create, toggle, delete), and error paths where visible. Keep each test file under 200 lines; extract shared render helpers if duplication emerges.
- **Test scenarios (per component/hook):**
  - Happy path: renders with mock data, displays expected content.
  - Edge case: empty state renders correct placeholder.
  - Error path: backend rejection surfaces a notification or inline error.
  - Integration scenario: user action triggers the correct service call with expected arguments.
- **Verification:** `npx vitest run` passes and the new files contribute to the test count.

### U3. Add Rust unit tests for project/task commands

- **Goal:** Cover the most complex and most-used command group with isolated database tests.
- **Requirements:** R3
- **Dependencies:** U1
- **Files:**
  - `src-tauri/src/commands/projects.rs` (append `#[cfg(test)]` module)
  - `src-tauri/src/commands/mod.rs` (add shared test helper)
- **Approach:** Add a `test_helpers` module in `commands/mod.rs` that builds an `AppState` from an in-memory connection and exposes a helper returning `State<AppState>`. In `projects.rs`, add tests for project CRUD, phase CRUD, task main/sub CRUD, `toggle_task_sub`, `move_task_sub`, `get_project_progress`, `get_gantt_data`, and `create_task_relation` cycle detection.
- **Test scenarios:**
  - Happy path: create → read → update → delete works for project, phase, main, sub.
  - Edge case: `get_project_progress` returns 0 for a project with no subs.
  - Error path: `create_task_relation` rejects self-relations and cycles.
  - Integration scenario: deleting a phase cascades to mains and subs via foreign keys.
- **Verification:** `cargo test --manifest-path src-tauri/Cargo.toml --lib projects::` passes.

### U4. Add Rust unit tests for skills, bookmarks, and dashboard commands

- **Goal:** Cover the next three command groups that drive user-facing features.
- **Requirements:** R3
- **Dependencies:** U3
- **Files:**
  - `src-tauri/src/commands/skills.rs` (append tests)
  - `src-tauri/src/commands/bookmarks.rs` (append tests)
  - `src-tauri/src/commands/dashboard.rs` (append tests)
- **Approach:** Use the shared helper from U3. For skills, test category CRUD and skill upsert. For bookmarks, test CRUD and category grouping. For dashboard, test section/card CRUD, countdown CRUD, and pomodoro completion.
- **Test scenarios:**
  - Happy path: each CRUD command round-trips through the database.
  - Edge case: empty lists return `Ok(vec![])`.
  - Error path: deleting a non-existent id returns `Ok(())` without panic.
  - Integration scenario: deleting a dashboard section cascades to its cards.
- **Verification:** `cargo test --manifest-path src-tauri/Cargo.toml --lib` passes with new tests included.

### U5. Create the test-results report generator

- **Goal:** Provide a single command that runs both test suites and produces a readable markdown report.
- **Requirements:** R4
- **Dependencies:** None (can be developed in parallel with U2–U4)
- **Files:**
  - `scripts/generate-test-report.cjs` (new)
  - `package.json` (add `test:report` script)
- **Approach:** The script shells out to `npx vitest run --reporter=json --outputFile=.vitest-report.json` and `cargo test --manifest-path src-tauri/Cargo.toml --lib --message-format=json -- -Z unstable-options --report-time` (fallback to standard output parsing if nightly flags are unavailable). It parses both outputs, counts passed/failed/skipped tests, lists failing test names, and writes a markdown report to `docs/test-reports/YYYY-MM-DD-test-results.md` with a summary table and per-suite details.
- **Test scenarios:**
  - Happy path: both suites pass; report shows all green.
  - Error path: a test fails; report lists the failure and exits with non-zero status so CI fails.
  - Edge case: Vitest report file is missing; script falls back to console output parsing.
- **Verification:** `npm run test:report` runs without unhandled exceptions and creates the report file.

### U6. Run full verification and produce the final report

- **Goal:** Validate the new tests and generate the deliverable test-results report.
- **Requirements:** R5, R6
- **Dependencies:** U2, U3, U4, U5
- **Files:**
  - `docs/test-reports/2026-07-08-test-results.md` (new)
  - `.github/workflows/ci.yml` (append optional report artifact upload)
- **Approach:** Run `npx tsc --noEmit`, `npm run test:report`, and `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`. Fix any failures. Add a CI step that uploads the generated report as an artifact on PRs/pushes.
- **Test scenarios:**
  - Happy path: all checks pass and the report is generated.
  - Error path: clippy or type check fails; fix the underlying issue before finishing.
- **Verification:** CI workflow passes and the report file exists in `docs/test-reports/`.

## Verification Contract

- `npx tsc --noEmit` exits 0.
- `npx vitest run` exits 0 and the frontend test count is higher than the baseline of 33.
- `cargo test --manifest-path src-tauri/Cargo.toml --lib` exits 0 and the Rust test count is higher than the baseline of 23.
- `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` exits 0.
- `npm run test:report` exits 0 and writes `docs/test-reports/YYYY-MM-DD-test-results.md`.
- The report contains: summary counts, list of test files/command modules covered, and any failures.

## Definition of Done

- All implementation units are complete and verified.
- At least 20 new frontend tests and 30 new Rust tests are running and passing.
- `docs/test-reports/2026-07-08-test-results.md` is committed and readable.
- CI remains green on the PR branch.
- No hardcoded secrets, paths, or environment-specific values in new scripts.

## Scope Boundaries

### In Scope
- Frontend unit tests for React components, hooks, and stores.
- Rust unit tests for Tauri command modules using in-memory SQLite.
- A Node-based test-results report generator.
- One committed markdown report summarizing the run.

### Deferred to Follow-Up Work
- Full Tauri end-to-end tests requiring a WebView runtime.
- Visual regression or screenshot testing.
- Performance/load testing.
- Code-coverage percentage targets beyond "higher than baseline."

## Risks & Dependencies

- **Risk:** Constructing a valid `tauri::State<AppState>` in Rust tests may require private Tauri internals. **Mitigation:** Use a helper that builds `AppState` and wraps it with `State::from(&managed_state)` if available, or refactor the most testable logic into pure functions that take `&Connection` directly.
- **Risk:** New tests may surface existing bugs that were previously untested. **Mitigation:** Fix genuine bugs as part of this plan; do not weaken tests to make them pass. Document any fixes in commit messages.
- **Risk:** Parsing Cargo JSON output can be fragile across toolchain versions. **Mitigation:** Use the `--message-format=json` events for test results and fall back to human-readable output if parsing fails.
- **Dependency:** Rust toolchain must support the commands used by the report script. The existing CI already runs them, so this is validated.
