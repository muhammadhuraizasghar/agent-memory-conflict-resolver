# Architecture

This crate is deliberately small: one library module (`src/lib.rs`),
one CLI (`src/main.rs`), no external crates. This document explains
how a batch of memory records becomes a set of auditable decisions,
and where the seams are if you need to extend it.

## Pipeline

1. **Ingestion.** Records arrive either constructed in code
   (`MemoryRecord::new`, optionally `.with_provenance(...)`) or parsed
   from the pipe-delimited text format by `parse_records`. Trust is
   clamped to `[0.0, 1.0]` at construction, and non-finite trust
   values are rejected by the parser and sanitized to `0.0` by the
   constructor, so scoring never sees a `NaN`.
2. **Grouping.** `detect_conflicts` groups records by the normalized
   `(subject, predicate)` pair in a `BTreeMap`, which makes group
   iteration order deterministic (sorted by subject, then predicate)
   regardless of input order. Records inside a group are sorted by
   `recorded_at`.
3. **Conflict test.** A group is a conflict only when it holds more
   than one distinct normalized value. Normalization lowercases,
   trims, collapses internal whitespace and strips trailing `.`, `,`
   or `;`, so `"Lahore "`, `"lahore."` and `"Lahore"` agree and never
   reach the resolver.
4. **Scoring.** `score` maps each record to a single `f64` under the
   chosen `Policy`: raw timestamp for `NewestWins`,
   `trust * 1e12 + recorded_at` for `TrustedSourceWins` (trust first,
   recency as tie-break), and `0.7 * trust + 0.3 * recency_weight`
   for `Weighted`, where `recency_weight` decays with a 30-day
   half-life relative to the injected `now`.
5. **Decision.** `resolve` sorts by score descending. Under
   `Weighted`, if the top two records disagree on value and their
   scores are within `margin_milli / 1000`, the decision is
   `AskUser` with both candidate ids; otherwise the top record wins.
   The escalation check compares normalized values, so two records
   that agree with each other never trigger an escalation just
   because their scores are close.
6. **Audit.** Every `Resolution` carries the per-record scores in
   conflict record order plus a human-readable `reason`.
   `resolutions_json` renders the same data as JSON with full string
   escaping, for storage in an audit log.

## Design choices worth knowing

- **Injected clock.** `now` is a parameter everywhere instead of a
  call to the system clock. Resolutions are reproducible: replaying
  the same records with the same `now` and policy always produces
  the same decision, which is what makes the audit log meaningful
  and the evaluation suite deterministic.
- **Margin in milli-units.** `Policy::Weighted { margin_milli }`
  stores the escalation margin as an integer so `Policy` can derive
  `Eq`. A margin of `50` means scores within `0.05` escalate.
- **Hand-rendered JSON.** With zero dependencies there is no serde;
  `resolutions_json` escapes quotes, backslashes and control
  characters itself. If you embed this crate in a larger system,
  prefer serializing the `Resolution` structs with your own stack
  and treat the built-in renderer as a convenience.
- **Exact-match grouping.** Conflict detection is exact on the
  normalized `(subject, predicate)` key. Semantic equivalence
  (`"lives in"` vs `"city"`, `"NYC"` vs `"New York"`) is out of
  scope; an embedding-based matcher would sit in front of
  `detect_conflicts` and rewrite keys before grouping.

## Evaluation harness

`eval_cases` builds eight labeled stores (moved city, stale tool vs
user correction, document vs agent summary, equal-trust tie, changed
preference, low-trust scrape, consistent duplicates, disagreeing
tools) and `run_eval` scores a policy against them. It exists so a
policy change can be checked against known-correct behaviour before
it ships: run `cargo run --release -- eval` after touching scoring
weights, the half-life, or normalization.
