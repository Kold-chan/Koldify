---
name: rust-guidelines
description: Microsoft Pragmatic Rust Guidelines (M-* rules on correctness, panics, unsafe, errors, API/library UX, performance, docs, testing). Apply when writing, editing, reviewing, or refactoring Rust code in this workspace (crates/rustify-*, vendor/rust-glass, Cargo.toml). Triggers on Rust work, new modules/types/traits, error handling design, async/tokio hot paths, clippy/lint questions.
metadata:
  author: Microsoft Corporation
  license: MIT
  source: https://microsoft.github.io/rust-guidelines/agents/all.txt
  fetched: "2026-10-22"
---

# Pragmatic Rust Guidelines (Microsoft)

Source: <https://microsoft.github.io/rust-guidelines/agents/index.html> (agent dump:
<https://microsoft.github.io/rust-guidelines/agents/all.txt>, repo:
<https://github.com/microsoft/rust-guidelines>). Fetched 2026-10-22.

Copyright (c) Microsoft Corporation. Licensed under the MIT license; the full license text
is in [`references/LICENSE.md`](references/LICENSE.md). The `references/*.md` files are the
upstream text split by chapter, unmodified apart from a two-line source/license header.
This file is an index and a summary; when a rule matters for the change at hand, read its
full text (rationale, examples, exceptions) in the reference file listed below.

## Project-specific overrides (these win)

Where these guidelines conflict with this repo's rules, the repo wins:

- **Workspace layout:** crates are flat under `crates/rustify-*` (`rustify-proto`,
  `rustify-core`, `rustify-audio`, `rustify-player`, `rustify-cli`, `rustify`), not
  `apps/`/`libs/`. `vendor/rust-glass` is a vendored workspace dependency; shared
  settings/versions live in the root `Cargo.toml`.
- **Offline builds:** use `cargo build --release --offline --workspace` and
  `cargo test --offline --workspace`. Dependencies are locked/vendored, so avoid adding
  crates casually and keep `.github/workflows/test.yml` passing on Linux, Windows and macOS.
- **Crate boundaries:** `crates/rustify/src` is UI/controller code. The single audio engine
  is `rustify_player::Player`; catalog/auth/`SpClient`/lyrics/DJ live in `rustify-core`;
  decoding/cpal/EQ live in `rustify-audio`; GraphQL/protobuf protocol definitions live in
  `rustify-proto`. Do not replace decoders with ffmpeg/external processes.
- **UI and languages:** keep user-facing text in the i18n catalogs for English, Russian,
  Polish, German and Spanish (`crates/rustify/src/i18n/*_a.json`, `*_b.json`). `tr("...")`
  keys are exact English strings. UI primitives and glass styling come from
  `vendor/rust-glass`; prefer existing widgets.
- **Platform code:** Windows-specific code is gated with `#[cfg(windows)]`; macOS/Linux
  branches must keep compiling. Canvas/video decode is platform-gated.
- **Style match:** this codebase uses `use super::*` in UI modules and has existing
  formatting; match surrounding code rather than reformatting unrelated lines. Localized
  `unsafe` blocks for Windows/FFI must keep clear safety invariants.
- **Safety:** never run or open binaries, archives or scripts from GitHub issues, PRs,
  attachments or unknown links; inspect diffs/source only and build from source. Never
  commit or log Spotify access/refresh tokens, `dbrts`, session files or keys.

## Most important rules (summary)

Correctness and safety (`references/correctness.md`)
- **M-PANIC-IS-STOP** panics mean "stop the program", never error signalling or control flow.
- **M-PANIC-ON-BUG** detected programming bugs are not `Result` errors; but see the
  unwrap/expect override above.
- **M-PANIC-CONTINUATION** do not catch panics to continue; per-request `catch_unwind` only
  to drain, then restart.
- **M-UNSAFE / M-UNSAFE-IMPLIES-UB / M-UNSOUND** all code must be sound (here: no `unsafe`).

Errors and API shape (`references/libs-ux.md`)
- **M-ERRORS-CANONICAL-STRUCTS** library errors are situation-specific structs (with
  `Backtrace`, `is_xxx()` helpers), implementing `Display`, `Debug`, `std::error::Error`.
- **M-FROM-ERROR** canonical conversions via `From`, not ad-hoc `map_err`.
- **M-DI-HIERARCHY** for (async) dependencies prefer concrete types, then generics, then `dyn Trait`.
- **M-AVOID-WRAPPERS** no `Arc`/`Rc`/`Box`/`RefCell` in public APIs without reason.
- **M-SERVICES-CLONE** service types are cheaply `Clone` (`Arc<Inner>`).
- **M-INIT-BUILDER / M-INIT-CASCADED** builders for types with 4+ initialization
  permutations, cascade instead of long parameter lists; **M-BUILD-RESULT** validate in `.build()`.
- **M-ESSENTIAL-FN-INHERENT** core functionality is inherent, traits forward to it.
- **M-ASYNC-FN** `async fn` over returning `impl Future`; **M-TYPES-SEND** public types and
  futures are `Send`.
- **M-SIMPLE-ABSTRACTIONS** no `Foo<Bar<Baz>>` nesting forced on callers.
- **M-NO-PRELUDE**, **M-NO-GLOB-REEXPORTS**, **M-SINGLE-ITEM-PATH**: one visible path per item.

Universal (`references/universal.md`)
- **M-LOG-STRUCTURED** structured logging with message templates and named events, no
  string formatting into messages, redact sensitive data;
  **M-LOG-NOT-PRINT** no `println!` in production code.
- **M-PUBLIC-DEBUG** / **M-PUBLIC-DISPLAY** public types are `Debug`, readable ones `Display`
  (sensitive data redacted).
- **M-STRONG-TYPES** / **M-STRONG-TYPES-GUARD** proper type families and newtypes that
  enforce their invariants.
- **M-DOCUMENTED-MAGIC** magic values are named constants with a comment saying why.
- **M-SHORT-NAMES** / **M-WEASEL-WORDS** no `Manager`/`Service`/`Factory`-style filler names.
- **M-REGULAR-FN** prefer free functions over associated functions that do not need `Self`.
- **M-STATIC-VERIFICATION** compiler lints, clippy, rustfmt, cargo-audit etc.
- **M-UPSTREAM-GUIDELINES** follow the Rust API Guidelines, std conventions.

Performance (`references/performance.md`)
- **M-HOTPATH** identify and benchmark the hot path early; **M-THROUGHPUT** batch, avoid
  empty cycles; **M-YIELD-POINTS** long CPU work in async tasks yields.
- **M-INITIAL-CAPACITY**, **M-MEM-REUSE**, **M-BOX-DST**, **M-AVOID-INDIRECTION**,
  **M-FAST-HASHER**, **M-ASYNC-STACK-SIZE** (keep large locals out of hot futures).

Testing and resilience (`references/libs-resilience.md`, `references/ai.md`)
- **M-MOCKABLE-SYSCALLS** I/O behind mockable seams; **M-TEST-UTIL** test helpers behind a
  feature; **M-INTEGRATION-TESTS** under `tests/`; **M-AVOID-STATICS**.
- **M-TAUTOLOGICAL-TESTS** tests check properties/behaviour, not copied constants.

Docs (`references/docs.md`)
- **M-FIRST-DOC-SENTENCE** one-line summary (~15 words); **M-MODULE-DOCS**;
  **M-CANONICAL-DOCS** (Examples / Errors / Panics / Safety sections);
  **M-NO-META-DESIGN-DOCUMENTATION** document the end state, not the journey.

## Index: which reference to read

| File | Read when | Guidelines |
| --- | --- | --- |
| `references/ai.md` | designing APIs/tests agents will work with, any new module | M-DESIGN-FOR-AI, M-NO-META-DESIGN-DOCUMENTATION, M-RUST-SHAPED, M-SINGLE-ITEM-PATH, M-TAUTOLOGICAL-TESTS |
| `references/apps.md` | binary crates (`crates/rustify`, `crates/rustify-cli`) | M-APP-ERROR, M-MIMALLOC-APPS, M-TARGET-CPU |
| `references/correctness.md` | panics, error vs bug, unsafe/soundness | M-PANIC-CONTINUATION, M-PANIC-IS-STOP, M-PANIC-MESSAGE, M-PANIC-ON-BUG, M-UNSAFE-IMPLIES-UB, M-UNSAFE, M-UNSOUND |
| `references/docs.md` | writing doc comments / module docs | M-CANONICAL-DOCS, M-DOC-INLINE, M-FIRST-DOC-SENTENCE, M-MODULE-DOCS |
| `references/ffi.md` | FFI / C bindings (rare here) | M-FFI-NAMING, M-FFI-TRANSLATES, M-ISOLATE-DLL-STATE |
| `references/macros.md` | writing `macro_rules!` or proc macros | M-EXAMPLE-OVER-PROC, M-MACRO-HELPERS, M-MACRO-LAST-RESORT, M-MACRO-MAIN-CRATE, M-MACRO-VERSION-PIN, M-MACROS-DONT-LIE, M-PROC-IMPL, M-PROC-IMPLIED-ITEMS |
| `references/performance.md` | hot paths, async tasks, allocations, collections | M-ASYNC-STACK-SIZE, M-AVOID-INDIRECTION, M-BOX-DST, M-FAST-HASHER, M-HOTPATH, M-INITIAL-CAPACITY, M-LOG-OVERHEAD, M-MEM-REUSE, M-SHRINK-TO-FIT, M-THROUGHPUT, M-YIELD-POINTS |
| `references/project.md` | adding crates, editing `Cargo.toml`s | M-CARGO-WORKSPACE, M-CRATES-FLAT-FOLDER, M-CRATES-IN-WORKSPACE, M-LATEST-EDITION, M-MSRV |
| `references/universal.md` | any Rust change (naming, logging, lints, Debug/Display) | M-DOCUMENTED-MAGIC, M-LINT-OVERRIDE-EXPECT, M-LOG-STRUCTURED, M-PUBLIC-DEBUG, M-PUBLIC-DISPLAY, M-REGULAR-FN, M-SHORT-NAMES, M-SMALLER-CRATES, M-STATIC-VERIFICATION, M-UPSTREAM-GUIDELINES, M-WEASEL-WORDS |
| `references/libs-building.md` | cargo features, library defaults, `-sys` crates | M-FEATURES-ADDITIVE, M-OOBE, M-SYS-CRATES |
| `references/libs-interop.md` | public signatures of `libs/*` crates | M-DONT-LEAK-TYPES, M-ESCAPE-HATCHES, M-FOREIGN-REEXPORTS, M-IMPL-ASREF, M-IMPL-IO, M-IMPL-RANGEBOUNDS, M-TYPES-SEND |
| `references/libs-resilience.md` | testability, statics, builders, newtypes, logging | M-AVOID-STATICS, M-BUILD-RESULT, M-INTEGRATION-TESTS, M-LOG-NOT-PRINT, M-MOCKABLE-SYSCALLS, M-NO-GLOB-REEXPORTS, M-STRONG-TYPES-GUARD, M-STRONG-TYPES, M-TEST-UTIL |
| `references/libs-ux.md` | API design: errors, generics vs dyn, builders, services, modules | M-ASYNC-FN, M-AVOID-WRAPPERS, M-BALANCED-MODULES, M-COLLECTION-TRAITS, M-DI-HIERARCHY, M-ERRORS-CANONICAL-STRUCTS, M-ESSENTIAL-FN-INHERENT, M-FROM-ERROR, M-INIT-BUILDER, M-INIT-CASCADED, M-NO-PRELUDE, M-PARAMETER-CONSISTENCY, M-SERVICES-CLONE, M-SIMPLE-ABSTRACTIONS |

Find one rule fast: `grep -n "M-FROM-ERROR" .agents/skills/rust-guidelines/references/*.md`.

When reviewing, cite guideline IDs (e.g. "violates M-PANIC-IS-STOP") so findings are
traceable to the full text.
