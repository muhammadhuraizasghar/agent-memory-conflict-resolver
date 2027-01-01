# Changelog

## Unreleased
- Trust is re-sanitized at scoring time via `effective_trust()`:
  record fields are public, so assigning `NaN` or `9.5` after
  construction bypassed `MemoryRecord::new` and could win a
  conflict or serialize as invalid JSON in the audit log
- `parse_records` accepts a UTF-8 BOM instead of folding it into
  the first record id or hiding a leading comment line
- Added `serialize_records`: export back to the pipe format with
  round-trip validation, rejecting unrepresentable fields by
  record id; added runnable `examples/current_facts.rs` for the
  agent read path. 27 tests
- `resolve` on an empty `Conflict` escalates with no candidates
  instead of panicking; `recency_weight` uses saturating subtraction
  so extreme timestamps (e.g. `i64::MIN` from a corrupt import) read
  as very old instead of overflowing
- `TrustedSourceWins` now compares trust before recency as documented;
  the flattened audit score let a 32-year timestamp gap override a
  0.001 trust edge
- `parse_records` rejects trust outside `[0, 1]` and
  punctuation-only subject/predicate/value fields that normalize to
  an empty fact
- Added `current_facts`: one believed value per group for the agent
  read path, with escalated groups reporting `value: None`
- CLI argument shape is strict: unknown or extra arguments fail with
  usage instead of being silently ignored (`resolve file --jsoon`
  previously printed text output); README updated, 24 tests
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
