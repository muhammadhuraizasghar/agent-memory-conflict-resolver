//! Runnable example: what an agent should do with `Decision::AskUser`.
//!
//! Run: `cargo run --release --example escalation_workflow`
//!
//! Two equally trusted sources disagree about the user's city, so the
//! weighted policy escalates instead of guessing. The example then
//! records the user's answer as a fresh, high-trust memory (the way a
//! real agent would after asking) and shows the same store resolving
//! cleanly, with the audit JSON for both steps.

use agent_memory_conflict_resolver::*;

fn main() {
    let now = 1_798_000_000i64;
    let day = 86_400i64;
    let policy = Policy::Weighted { margin_milli: 50 };

    let mut records = vec![
        MemoryRecord::new("m1", "user", "city", "Lahore", "user", 0.9, now - 10 * day)
            .with_provenance("onboarding form"),
        MemoryRecord::new("m2", "user", "city", "Karachi", "user", 0.9, now - 10 * day)
            .with_provenance("profile import"),
    ];

    let first = resolve_all(&records, policy, now);
    println!("step 1: {}", resolutions_json(&first));
    let candidates = match &first[0].decision {
        Decision::AskUser { candidate_ids } => candidate_ids.clone(),
        Decision::Resolved { .. } => panic!("expected escalation for an exact tie"),
    };
    println!("agent asks the user to choose between records {candidates:?}");

    // The user answers "Karachi". Store the confirmation as a new
    // record rather than editing history: provenance stays honest and
    // the fresh high-trust fact wins the next resolution outright.
    records.push(
        MemoryRecord::new("m3", "user", "city", "Karachi", "user", 0.98, now)
            .with_provenance("user confirmed after escalation"),
    );

    let second = resolve_all(&records, policy, now);
    println!("step 2: {}", resolutions_json(&second));
    match &second[0].decision {
        Decision::Resolved { winner_id, value } => {
            println!("resolved: {winner_id} = {value:?} ({})", second[0].reason);
            assert_eq!(value, "Karachi");
        }
        Decision::AskUser { .. } => panic!("confirmation should settle the conflict"),
    }
}
