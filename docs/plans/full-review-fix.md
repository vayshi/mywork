---
title: Full Project Review and Fix
date: 2026-07-07
artifact_contract: ce-unified-plan/v1
artifact_readiness: implementation-ready
execution: code
product_contract_source: ce-plan-bootstrap
---

# Full Project Review and Fix

## Goal Capsule

Comprehensively review the Personal OS project (Tauri 2 + React 19 + Rust), identify all issues across frontend and backend, fix them, and verify with tests.

## Problem Frame

Code review found 47 issues: 2 critical, 9 high, 20 medium, 16 low. The critical and high issues must be fixed to prevent data corruption, crashes, and security vulnerabilities.

## Implementation Units

### IU-1: Fix Critical SQL Bug in get_gantt_data
- **File**: `src-tauri/src/commands/projects.rs:826-833`
- **Issue**: SQL query uses `{ph}` twice but only N params provided (should be 2N)
- **Fix**: Duplicate the ids iterator to match the placeholder count

### IU-2: Fix Agent Panics (expect → graceful error handling)
- **Files**: `src-tauri/src/agent.rs:117,130,306,325`
- **Issue**: `.expect()` calls crash app on DB errors
- **Fix**: Replace with `map_err` + `?` or log-and-continue

### IU-3: Add Path Validation in scan_skills_directory
- **File**: `src-tauri/src/commands/skills.rs:242-249`
- **Issue**: No validation on dir_path against allowed roots
- **Fix**: Validate using `validate_path_any_root`

### IU-4: Fix EditorPane Auto-Save Data Corruption
- **File**: `src/modules/writing/EditorPane.tsx:59-96`
- **Issue**: Stale file path in debounced save overwrites new file with old content
- **Fix**: Cancel pending save timer when filePath changes, add guard in timer callback

### IU-5: Fix ReviewModule Debounce Timer Leak
- **File**: `src/modules/review/ReviewModule.tsx:91-101`
- **Issue**: debounceSave never clears previous timers
- **Fix**: Use useRef for timer, clear before setting new one

### IU-6: Fix XSS in Markdown Preview
- **File**: `src/modules/writing/EditorPane.tsx:179-195`
- **Issue**: dangerouslySetInnerHTML with unsanitized markdown
- **Fix**: Add HTML entity escaping before markdown-to-HTML conversion

### IU-7: Fix iframe Sandbox Bypass
- **File**: `src/modules/online-docs/OnlineDocsModule.tsx:189`
- **Issue**: `allow-scripts allow-same-origin` together removes sandbox protection
- **Fix**: Remove `allow-same-origin`

### IU-8: Fix PlanCard Stale State on New Plan
- **File**: `src/modules/concierge/PlanCard.tsx:14-17`
- **Issue**: useState initializers don't re-run on prop changes
- **Fix**: Add useEffect to reset checkbox state when plan prop changes

### IU-9: Fix N+1 IPC in TimeViews
- **File**: `src/modules/projects/TimeViews.tsx:36-64`
- **Issue**: Sequential IPC calls create O(N³) calls
- **Fix**: Use getGanttData or parallelize with Promise.all

### IU-10: Fix Clippy Warnings
- **Files**: `src-tauri/src/agent.rs:259`, `src-tauri/src/commands/knowledge.rs:79,88,126`
- **Issue**: too_many_arguments, doc_lazy_continuation, collapsible_str_replace
- **Fix**: Suppress warning for make_finding, fix doc comment, use array replace syntax

### IU-11: Fix useAsyncData Stale Closure
- **File**: `src/hooks/useAsyncData.ts:34-49`
- **Issue**: fetcher not in deps array, stale closure risk
- **Fix**: Use useRef for latest fetcher

### IU-12: Fix Inconsistent Path Validation (delete_file/rename_file)
- **File**: `src-tauri/src/fs.rs:255-284`
- **Issue**: delete_file/rename_file use single root while others use multi-root
- **Fix**: Switch to get_allowed_roots + validate_path_any_root

### IU-13: Fix LIKE Wildcards in Global Search
- **File**: `src-tauri/src/commands/search.rs:25`
- **Issue**: User input not escaped for LIKE wildcards
- **Fix**: Escape % and _ before wrapping

### IU-14: Fix Missing ARIA Attributes
- **Files**: `src/components/common/ProgressBar.tsx`, `src/components/common/GlobalSearch.tsx`
- **Issue**: Missing role/aria attributes
- **Fix**: Add role="progressbar" and role="dialog" aria-modal

### IU-15: Fix useChat Stale Closure
- **File**: `src/hooks/useChat.ts:77-123`
- **Issue**: sendMessage closure captures stale messages
- **Fix**: Use functional updates for setMessages

## Verification Contract

- Run `npx tsc --noEmit` — must pass with 0 errors
- Run `npx vitest run` — all tests must pass
- Run `cargo test` — all tests must pass
- Run `cargo clippy` — 0 warnings
- Manual verification of critical fixes via code inspection

## Risks

- Some fixes may require updating tests
- Clippy fix for `make_finding` may need structural refactor
- Path validation changes in skills.rs need careful testing
