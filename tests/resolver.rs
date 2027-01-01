use agent_memory_conflict_resolver::*;

const NOW: i64 = 1_798_000_000;
const DAY: i64 = 86_400;

fn r(id: &str, val: &str, src: &str, trust: f64, age: i64) -> MemoryRecord {
    MemoryRecord::new(id, "user", "city", val, src, trust, NOW - age * DAY)
}

#[test]
fn consistent_duplicates_are_not_conflicts() {
    let recs = vec![r("a", "Lahore", "user", 0.9, 10), r("b", "lahore.", "tool", 0.5, 1)];
    assert!(detect_conflicts(&recs).is_empty());
}

#[test]
fn detects_distinct_values() {
    let recs = vec![r("a", "Lahore", "user", 0.9, 10), r("b", "Karachi", "user", 0.9, 1)];
    let c = detect_conflicts(&recs);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].values, vec!["karachi", "lahore"]);
}

#[test]
fn newest_wins_picks_recent() {
    let recs = vec![r("a", "Lahore", "user", 0.9, 90), r("b", "Karachi", "user", 0.9, 2)];
    let res = resolve_all(&recs, Policy::NewestWins, NOW);
    assert!(matches!(&res[0].decision, Decision::Resolved { value, .. } if value == "Karachi"));
}

#[test]
fn trusted_source_beats_fresh_low_trust() {
    let recs = vec![r("a", "Wrong", "web-scrape", 0.2, 0), r("b", "Right", "user", 0.95, 30)];
    let res = resolve_all(&recs, Policy::TrustedSourceWins, NOW);
    assert!(matches!(&res[0].decision, Decision::Resolved { value, .. } if value == "Right"));
}

#[test]
fn weighted_escalates_close_call() {
    let recs = vec![r("a", "Lahore", "user", 0.9, 10), r("b", "Karachi", "user", 0.9, 10)];
    let res = resolve_all(&recs, Policy::Weighted { margin_milli: 50 }, NOW);
    assert!(matches!(res[0].decision, Decision::AskUser { .. }));
}

#[test]
fn weighted_resolves_clear_winner() {
    let recs = vec![r("a", "Lahore", "agent-summary", 0.4, 1), r("b", "Karachi", "user", 0.95, 5)];
    let res = resolve_all(&recs, Policy::Weighted { margin_milli: 50 }, NOW);
    assert!(matches!(&res[0].decision, Decision::Resolved { value, .. } if value == "Karachi"));
}

#[test]
fn recency_decay_half_life() {
    assert!((recency_weight(NOW, NOW) - 1.0).abs() < 1e-9);
    assert!((recency_weight(NOW - 30 * DAY, NOW) - 0.5).abs() < 1e-9);
    assert!((recency_weight(NOW - 60 * DAY, NOW) - 0.25).abs() < 1e-9);
}

#[test]
fn trust_is_clamped() {
    assert_eq!(MemoryRecord::new("x", "s", "p", "v", "src", 2.0, NOW).trust, 1.0);
    assert_eq!(MemoryRecord::new("x", "s", "p", "v", "src", -1.0, NOW).trust, 0.0);
}

#[test]
fn parse_records_round_trip_and_errors() {
    let text = "# comment\nm1|user|city|Lahore|user|0.95|1798000000|note\n\nm2|user|city|Karachi|user|0.9|1798100000\n";
    let recs = parse_records(text).unwrap();
    assert_eq!(recs.len(), 2);
    assert_eq!(recs[0].provenance, "note");
    assert!(parse_records("too|few|fields").is_err());
    assert!(parse_records("m1|u|c|v|s|notanumber|123").is_err());
}

#[test]
fn json_audit_log_shape() {
    let recs = vec![r("a", "Lahore", "user", 0.9, 90), r("b", "Karachi", "user", 0.9, 2)];
    let json = resolutions_json(&resolve_all(&recs, Policy::Weighted { margin_milli: 50 }, NOW));
    assert!(json.contains("\"type\":\"resolved\""));
    assert!(json.contains("\"value\":\"Karachi\""));
    assert!(json.contains("\"scores\""));
}

#[test]
fn separate_subjects_do_not_conflict() {
    let recs = vec![
        MemoryRecord::new("a", "user", "city", "Lahore", "user", 0.9, NOW),
        MemoryRecord::new("b", "company", "city", "Karachi", "user", 0.9, NOW),
    ];
    assert!(detect_conflicts(&recs).is_empty());
}

#[test]
fn eval_weighted_policy_is_perfect_on_labeled_cases() {
    let report = run_eval(Policy::Weighted { margin_milli: 50 }, NOW);
    assert_eq!(report.correct, report.total, "failures: {:?}", report.failures);
}

#[test]
fn eval_newest_wins_fails_trust_cases() {
    // Honest baseline: recency alone cannot pass the labeled suite.
    let report = run_eval(Policy::NewestWins, NOW);
    assert!(report.correct < report.total);
}

#[test]
fn non_finite_trust_never_wins() {
    // NaN/inf trust is sanitized to 0.0 at construction and rejected
    // by the parser, so a malformed record cannot poison scoring.
    assert_eq!(MemoryRecord::new("x", "s", "p", "v", "src", f64::NAN, NOW).trust, 0.0);
    assert_eq!(MemoryRecord::new("x", "s", "p", "v", "src", f64::INFINITY, NOW).trust, 0.0);
    assert!(parse_records("m1|u|city|v|s|NaN|123").is_err());
    assert!(parse_records("m1|u|city|v|s|inf|123").is_err());
    let recs = vec![r("a", "Lahore", "user", f64::NAN, 0), r("b", "Karachi", "user", 0.9, 30)];
    let res = resolve_all(&recs, Policy::Weighted { margin_milli: 50 }, NOW);
    assert!(matches!(&res[0].decision, Decision::Resolved { value, .. } if value == "Karachi"));
}

#[test]
fn json_escapes_control_characters() {
    let recs = vec![
        r("a", "line one\nline two\t\"quoted\"", "user", 0.95, 1),
        r("b", "other", "user", 0.5, 1),
    ];
    let json = resolutions_json(&resolve_all(&recs, Policy::Weighted { margin_milli: 50 }, NOW));
    assert!(json.contains("line one\\nline two\\t\\\"quoted\\\""));
    assert!(!json.contains("line one\nline two"));
}

#[test]
fn provenance_may_contain_pipes() {
    let recs = parse_records("m1|user|city|Lahore|user|0.95|1798000000|chat 42 | turn 7").unwrap();
    assert_eq!(recs[0].provenance, "chat 42 | turn 7");
}

#[test]
fn parse_records_rejects_empty_fields_and_duplicate_ids() {
    // Empty subject/value used to parse fine and group under ("", ""),
    // surfacing as a spurious conflict with an unidentifiable winner.
    for bad in [
        "|user|city|Lahore|user|0.9|123",
        "m1||city|Lahore|user|0.9|123",
        "m1|user||Lahore|user|0.9|123",
        "m1|user|city||user|0.9|123",
        "m1|user|city|Lahore||0.9|123",
        "m1|user|city|  |user|0.9|123",
    ] {
        assert!(parse_records(bad).is_err(), "accepted: {bad:?}");
    }
    let dup = "m1|user|city|Lahore|user|0.9|123\nm1|user|city|Karachi|user|0.9|124";
    let err = parse_records(dup).unwrap_err();
    assert!(err.contains("duplicate id"), "unexpected error: {err}");
    assert!(err.contains("line 2"), "error should name the line: {err}");
}

#[test]
fn weighted_escalation_names_every_candidate_within_margin() {
    // Three-way tie: the user must see all three options, not top two.
    let recs = vec![
        r("a", "Lahore", "user", 0.9, 10),
        r("b", "Karachi", "user", 0.9, 10),
        r("c", "Multan", "user", 0.9, 10),
    ];
    let res = resolve_all(&recs, Policy::Weighted { margin_milli: 50 }, NOW);
    match &res[0].decision {
        Decision::AskUser { candidate_ids } => {
            assert_eq!(candidate_ids.len(), 3, "candidates: {candidate_ids:?}");
            for id in ["a", "b", "c"] {
                assert!(candidate_ids.iter().any(|x| x == id));
            }
        }
        other => panic!("expected AskUser, got {other:?}"),
    }
    // A runner-up agreeing with the leader is not a candidate, but a
    // close challenger behind it still forces escalation.
    let recs = vec![
        r("a", "Lahore", "user", 0.9, 10),
        r("b", "lahore.", "tool:crm", 0.9, 10),
        r("c", "Karachi", "user", 0.9, 10),
    ];
    let res = resolve_all(&recs, Policy::Weighted { margin_milli: 50 }, NOW);
    match &res[0].decision {
        Decision::AskUser { candidate_ids } => {
            assert!(candidate_ids.iter().any(|x| x == "c"), "candidates: {candidate_ids:?}");
            assert_eq!(candidate_ids.len(), 2, "agreeing runner-up excluded: {candidate_ids:?}");
        }
        other => panic!("expected AskUser, got {other:?}"),
    }
}

#[test]
fn exact_ties_resolve_deterministically_regardless_of_input_order() {
    // Same trust, same timestamp, opposite values: before the fix the
    // winner flipped with input order under NewestWins.
    let forward = vec![r("a", "Lahore", "user", 0.9, 10), r("b", "Karachi", "user", 0.9, 10)];
    let reversed = vec![r("b", "Karachi", "user", 0.9, 10), r("a", "Lahore", "user", 0.9, 10)];
    for policy in [Policy::NewestWins, Policy::TrustedSourceWins] {
        let w1 = resolve_all(&forward, policy, NOW)[0].decision.clone();
        let w2 = resolve_all(&reversed, policy, NOW)[0].decision.clone();
        assert_eq!(w1, w2, "policy {policy} flipped with input order");
    }
    // Conflict record order is deterministic too.
    let c1 = detect_conflicts(&forward);
    let c2 = detect_conflicts(&reversed);
    let ids = |c: &Vec<Conflict>| c[0].records.iter().map(|x| x.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&c1), ids(&c2));
    // Weighted still escalates an exact tie instead of tie-breaking.
    let res = resolve_all(&forward, Policy::Weighted { margin_milli: 0 }, NOW);
    assert!(matches!(res[0].decision, Decision::AskUser { .. }));
}

#[test]
fn empty_conflict_escalates_instead_of_panicking() {
    let c = Conflict { subject: "user".into(), predicate: "city".into(), records: vec![], values: vec![] };
    for policy in [Policy::NewestWins, Policy::TrustedSourceWins, Policy::Weighted { margin_milli: 50 }] {
        let res = resolve(&c, policy, NOW);
        assert!(matches!(&res.decision, Decision::AskUser { candidate_ids } if candidate_ids.is_empty()));
    }
}

#[test]
fn recency_weight_survives_extreme_timestamps() {
    // i64::MIN used to overflow `now - recorded_at` (panic in debug,
    // wrap to a negative age in release, i.e. weight 1.0 for the
    // oldest possible record).
    assert!(recency_weight(i64::MIN, NOW) < 1e-9);
    assert_eq!(recency_weight(NOW + 10 * DAY, NOW), 1.0); // future-dated: no bonus past 1
}

#[test]
fn trusted_source_wins_by_trust_before_recency() {
    // 0.901 vs 0.900 trust, but the trusted record is 40 years older.
    // The flattened score let the timestamp gap override the trust
    // edge; the policy must compare trust first.
    let recs = vec![
        r("a", "Lahore", "user", 0.901, 40 * 365),
        r("b", "Karachi", "tool:crm", 0.900, 0),
    ];
    let res = resolve_all(&recs, Policy::TrustedSourceWins, NOW);
    assert!(matches!(&res[0].decision, Decision::Resolved { winner_id, .. } if winner_id == "a"));
    // Equal trust still falls back to recency.
    let recs = vec![r("a", "Lahore", "user", 0.9, 90), r("b", "Karachi", "user", 0.9, 1)];
    let res = resolve_all(&recs, Policy::TrustedSourceWins, NOW);
    assert!(matches!(&res[0].decision, Decision::Resolved { winner_id, .. } if winner_id == "b"));
}

#[test]
fn parse_records_rejects_out_of_range_trust_and_punctuation_only_fields() {
    // 9.5 is a typo for 0.95; clamping it to 1.0 would let a data
    // error win every conflict it enters.
    for bad in ["m1|u|city|v|s|9.5|123", "m1|u|city|v|s|-0.1|123", "m1|u|city|v|s|1.0001|123"] {
        assert!(parse_records(bad).is_err(), "accepted: {bad:?}");
    }
    assert!(parse_records("m1|u|city|v|s|1|123").is_ok());
    assert!(parse_records("m1|u|city|v|s|0|123").is_ok());
    for bad in ["m1|...|city|v|s|0.9|123", "m1|u|city|...|s|0.9|123", "m1|u|;|v|s|0.9|123"] {
        assert!(parse_records(bad).is_err(), "accepted: {bad:?}");
    }
}

#[test]
fn current_facts_collapses_store_and_surfaces_escalations() {
    let recs = vec![
        r("a", "Lahore", "user", 0.9, 90),
        r("b", "Karachi", "user", 0.95, 2),
        MemoryRecord::new("c", "user", "theme", "dark", "user", 0.9, NOW - DAY),
        MemoryRecord::new("d", "user", "diet", "vegetarian", "user", 0.9, NOW - 10 * DAY),
        MemoryRecord::new("e", "user", "diet", "non-vegetarian", "user", 0.9, NOW - 10 * DAY),
    ];
    let facts = current_facts(&recs, Policy::Weighted { margin_milli: 50 }, NOW);
    assert_eq!(facts.len(), 3);
    let by_pred = |p: &str| facts.iter().find(|f| f.predicate == p).unwrap();
    assert_eq!(by_pred("city").value.as_deref(), Some("Karachi"));
    assert!(by_pred("city").contested);
    assert_eq!(by_pred("theme").value.as_deref(), Some("dark"));
    assert!(!by_pred("theme").contested);
    // Escalated group: no value to act on, and it says so.
    assert_eq!(by_pred("diet").value, None);
    assert_eq!(by_pred("diet").record_id, None);
    assert!(by_pred("diet").contested);
    assert!(current_facts(&[], Policy::NewestWins, NOW).is_empty());
}

#[test]
fn trust_assigned_after_construction_is_resanitized_at_scoring() {
    // Fields are public: assigning NaN or an out-of-range trust after
    // construction bypassed MemoryRecord::new, and the NaN record
    // could win TrustedSourceWins on the recency tie-break while its
    // audit score serialized as invalid JSON.
    let mut bad = r("bad", "Karachi", "scrape", 0.2, 0);
    bad.trust = f64::NAN;
    let good = r("good", "Lahore", "user", 0.9, 30);
    assert_eq!(bad.effective_trust(), 0.0);
    for policy in [Policy::TrustedSourceWins, Policy::Weighted { margin_milli: 50 }] {
        let conflicts = detect_conflicts(&[bad.clone(), good.clone()]);
        let res = resolve(&conflicts[0], policy, NOW);
        assert!(matches!(&res.decision, Decision::Resolved { winner_id, .. } if winner_id == "good"), "{policy}: {res:?}");
        assert!(res.scores.iter().all(|(_, v)| v.is_finite()));
        assert!(!resolutions_json(&[res]).contains("NaN"));
    }
    bad.trust = 9.5;
    assert_eq!(bad.effective_trust(), 1.0);
}

#[test]
fn parse_records_accepts_utf8_bom() {
    let recs = parse_records("\u{feff}# export\nm1|user|city|Lahore|user|0.95|1798000000\n").unwrap();
    assert_eq!(recs.len(), 1);
    assert_eq!(recs[0].id, "m1");
    let recs = parse_records("\u{feff}m1|user|city|Lahore|user|0.95|1798000000").unwrap();
    assert_eq!(recs[0].id, "m1");
}

#[test]
fn serialize_records_round_trips_and_rejects_unrepresentable_fields() {
    let recs = vec![
        r("a", "Lahore", "user", 0.95, 10).with_provenance("chat 42 | turn 7"),
        r("b", "Karachi", "tool:crm", 0.6, 1),
    ];
    let text = serialize_records(&recs).unwrap();
    assert_eq!(parse_records(&text).unwrap(), recs);
    // A pipe in a fixed field would parse back as a different fact.
    let mut bad = r("c", "Lahore|Karachi", "user", 0.9, 1);
    assert!(serialize_records(&[bad.clone()]).unwrap_err().contains("\"c\""));
    bad.value = "Lahore".into();
    bad.provenance = "line one\nline two".into();
    assert!(serialize_records(&[bad]).is_err());
    assert_eq!(serialize_records(&[]).unwrap(), "");
}
