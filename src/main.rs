use agent_memory_conflict_resolver::*;
use std::process::ExitCode;

const NOW: i64 = 1_798_000_000; // fixed demo clock for reproducible output

fn demo_records() -> Vec<MemoryRecord> {
    let day = 86_400;
    vec![
        MemoryRecord::new("m1", "user", "city", "Lahore", "user", 0.95, NOW - 90 * day),
        MemoryRecord::new("m2", "user", "city", "Karachi", "user", 0.95, NOW - 2 * day)
            .with_provenance("user said: I moved last week"),
        MemoryRecord::new("m3", "company", "refund_days", "14", "agent-summary", 0.4, NOW - day),
        MemoryRecord::new("m4", "company", "refund_days", "30", "doc:handbook", 0.9, NOW - 60 * day),
        MemoryRecord::new("m5", "user", "diet", "vegetarian", "user", 0.9, NOW - 10 * day),
        MemoryRecord::new("m6", "user", "diet", "non-vegetarian", "user", 0.9, NOW - 10 * day),
        MemoryRecord::new("m7", "user", "theme", "dark", "user", 0.9, NOW - day),
    ]
}

fn print_resolutions(records: &[MemoryRecord], policy: Policy) {
    let conflicts = detect_conflicts(records);
    println!("{} records, {} conflict(s), policy={}\n", records.len(), conflicts.len(), policy);
    for c in &conflicts {
        println!("CONFLICT {}.{} -> values {:?}", c.subject, c.predicate, c.values);
        for r in &c.records {
            println!(
                "  {} = {:?}  source={} trust={:.2} age_days={} {}",
                r.id, r.value, r.source, r.trust, (NOW - r.recorded_at) / 86_400, r.provenance
            );
        }
        let res = resolve(c, policy, NOW);
        match &res.decision {
            Decision::Resolved { winner_id, value } => {
                println!("  => RESOLVED {} = {:?}\n     {}", winner_id, value, res.reason)
            }
            Decision::AskUser { candidate_ids } => {
                println!("  => ASK USER candidates={:?}\n     {}", candidate_ids, res.reason)
            }
        }
        println!();
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    // Strict argument shape: extra or unknown arguments are an error,
    // never silently ignored. `resolve file --jsoon` used to print
    // text output while the caller believed it asked for JSON, and
    // `demo extra` ran the demo as if nothing was wrong.
    let usage = "usage: demo | eval | resolve <file> [--json]";
    match args.get(1).map(String::as_str) {
        Some("demo") if args.len() == 2 => {
            print_resolutions(&demo_records(), Policy::Weighted { margin_milli: 50 });
            ExitCode::SUCCESS
        }
        Some("eval") if args.len() == 2 => {
            for policy in [
                Policy::NewestWins,
                Policy::TrustedSourceWins,
                Policy::Weighted { margin_milli: 50 },
            ] {
                let report = run_eval(policy, NOW);
                println!(
                    "{:20} {}/{} correct{}",
                    policy.to_string(),
                    report.correct,
                    report.total,
                    if report.failures.is_empty() {
                        String::new()
                    } else {
                        format!("  failures: {:?}", report.failures)
                    }
                );
            }
            ExitCode::SUCCESS
        }
        Some("resolve") => {
            let json = match args.len() {
                3 => false,
                4 if args[3] == "--json" => true,
                _ => {
                    eprintln!("{usage}");
                    return ExitCode::FAILURE;
                }
            };
            let path = &args[2];
            if path.starts_with("--") {
                eprintln!("{usage}");
                return ExitCode::FAILURE;
            }
            let text = match std::fs::read_to_string(path) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("cannot read {path}: {e}");
                    return ExitCode::FAILURE;
                }
            };
            match parse_records(&text) {
                Ok(records) => {
                    let policy = Policy::Weighted { margin_milli: 50 };
                    if json {
                        println!("{}", resolutions_json(&resolve_all(&records, policy, NOW)));
                    } else {
                        print_resolutions(&records, policy);
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
            }
        }
        None => {
            print_resolutions(&demo_records(), Policy::Weighted { margin_milli: 50 });
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!("unexpected arguments starting at {other:?}; {usage}");
            ExitCode::FAILURE
        }
    }
}
