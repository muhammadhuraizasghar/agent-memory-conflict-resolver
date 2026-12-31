# Changelog

## Unreleased
- `parse_records` now rejects empty `id`/`subject`/`predicate`/
  `value`/`source` fields and duplicate ids, with the offending line
  number; both previously parsed and could group under `("", "")`
  or make audit `winner_id` values ambiguous
- Weighted escalation names every candidate within the margin in
  `Decision::AskUser`, not just the top two, so three-way ties show
  the user all options; records agreeing with the leader are excluded
- Exact score ties now break deterministically (recency, then id)
  and conflict record order is stable for equal timestamps, so
  resolution no longer depends on input ordering
- Added runnable `examples/escalation_workflow.rs` (ask, confirm,
  re-resolve with audit JSON) and a README troubleshooting section;
  corrected the stale test count (19)
- Hardening: non-finite trust (`NaN`/inf) is rejected by `parse_records`
  and sanitized to `0.0` by `MemoryRecord::new`, so a malformed record
  cannot win a conflict by poisoning score comparisons
- Audit JSON now escapes control characters (newline, tab, and other
  C0 controls) in addition to quotes and backslashes
- `parse_records` preserves `|` characters inside the free-text
  provenance field instead of truncating at the first one
- Added `SECURITY.md` (trust/provenance threat model, caller
  responsibilities) and `docs/architecture.md` (pipeline, scoring,
  escalation and evaluation harness)

## 0.1.0
- Conflict detection over (subject, predicate) groups with value normalization
- Policies: newest-wins, trusted-source-wins, weighted trust+recency with ask-user escalation
- CLI: demo, eval, resolve (text/JSON audit log)
- Labeled evaluation suite (8 cases) and benchmark example
