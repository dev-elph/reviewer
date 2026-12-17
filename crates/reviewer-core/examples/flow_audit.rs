//! Dev tool: checks a followed PR's Guided flow for orderings a reader would trip over, on a
//! *copy* of the app's data folder (see `flow_dump`). It prints:
//!
//! - **late preambles:** files whose module-level step (imports, constants) comes after another
//!   step of the same file, with the steps in between;
//! - **forward uses:** steps that use a changed node only shown later (dependencies first should
//!   have shown it before), except a file's module-level code using its own symbols (exports);
//! - **returns:** files the flow comes back to, with the sections of each visit.
//!
//! ```sh
//! cargo run -q -p reviewer-core --example flow_audit -- <data dir copy> <repository id> <PR>
//! ```

use std::collections::HashMap;

use reviewer_core::{Core, CoreConfig, ReadingDirection, RepositoryId, TestPlacement};
use reviewer_structure::{LinkKind, Node, NodeKind, SectionKind};

struct Step<'a> {
    node: &'a Node,
    section: usize,
    kind: SectionKind,
}

fn name(node: &Node) -> String {
    match node.kind {
        NodeKind::Module => "(imports, constants)".into(),
        NodeKind::File => "(whole file)".into(),
        _ => node.symbol.clone().unwrap_or_default(),
    }
}

fn short(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').collect();
    parts[parts.len().saturating_sub(2)..].join("/")
}

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(dir), Some(repo), Some(number)) = (args.next(), args.next(), args.next()) else {
        eprintln!("usage: flow_audit <data dir copy> <repository id> <PR number>");
        std::process::exit(2);
    };
    let core = Core::open(CoreConfig::new(dir)).expect("open the database copy");
    let built = core
        .pr_structure(
            RepositoryId(repo.parse().expect("repository id")),
            number.parse().expect("PR number"),
            ReadingDirection::DependenciesFirst,
            TestPlacement::WithCode,
        )
        .expect("structure");
    let s = &built.structure;

    let mut steps: Vec<Step> = Vec::new();
    for section in &s.sections {
        if matches!(section.kind, SectionKind::Noise) {
            continue;
        }
        for module in &section.modules {
            for file in &module.files {
                for node in &file.nodes {
                    steps.push(Step {
                        node,
                        section: section.number as usize,
                        kind: section.kind,
                    });
                }
            }
        }
    }
    let at: HashMap<&str, usize> = steps
        .iter()
        .enumerate()
        .map(|(i, step)| (step.node.id.as_str(), i))
        .collect();
    let label = |i: usize| {
        let step = &steps[i];
        format!(
            "{}. [{}:{:?}] {} :: {}",
            i + 1,
            step.section,
            step.kind,
            short(&step.node.path),
            name(step.node)
        )
    };

    println!("#{number}: {} steps", steps.len());

    // Late preambles.
    let mut first_of_file: HashMap<&str, usize> = HashMap::new();
    for (i, step) in steps.iter().enumerate() {
        first_of_file.entry(step.node.path.as_str()).or_insert(i);
    }
    let mut late = 0;
    for (i, step) in steps.iter().enumerate() {
        if step.node.kind != NodeKind::Module || step.node.test {
            continue;
        }
        let first = first_of_file[step.node.path.as_str()];
        if first < i {
            late += 1;
            println!(
                "  LATE PREAMBLE {} (file first at {}; {} steps later)",
                label(i),
                first + 1,
                i - first
            );
        }
    }

    // Forward uses.
    let mut forward = 0;
    for (i, step) in steps.iter().enumerate() {
        if step.node.test {
            continue;
        }
        for link in &step.node.depends_on {
            if link.removed || link.kind == LinkKind::Member {
                continue;
            }
            let Some(&j) = at.get(link.node.as_str()) else {
                continue;
            };
            if j <= i {
                continue;
            }
            let target = steps[j].node;
            let own_export = step.node.kind == NodeKind::Module && target.path == step.node.path;
            if own_export || step.node.cycle.is_some() && step.node.cycle == target.cycle {
                continue;
            }
            forward += 1;
            println!("  FORWARD {}  uses  {}", label(i), label(j));
        }
    }

    // Returns: maximal runs of one file's steps.
    let mut visits: HashMap<&str, Vec<(usize, SectionKind)>> = HashMap::new();
    let mut previous: Option<&str> = None;
    for (i, step) in steps.iter().enumerate() {
        let path = step.node.path.as_str();
        if previous != Some(path) {
            visits.entry(path).or_default().push((i, step.kind));
        }
        previous = Some(path);
    }
    let mut returns: Vec<(&str, &Vec<(usize, SectionKind)>)> = visits
        .iter()
        .filter(|(_, v)| v.len() > 1)
        .map(|(p, v)| (*p, v))
        .collect();
    returns.sort_by_key(|(_, v)| std::cmp::Reverse(v.len()));
    for (path, v) in returns.iter().take(8) {
        let list: Vec<String> = v
            .iter()
            .map(|(i, k)| format!("{}:{:?}", i + 1, k))
            .collect();
        println!(
            "  RETURNS {} ×{}: {}",
            short(path),
            v.len(),
            list.join(", ")
        );
    }
    println!(
        "  SUMMARY late_preambles={late} forward_uses={forward} files_returned_to={} (of {})",
        returns.len(),
        visits.len()
    );
}
