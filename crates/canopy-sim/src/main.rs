//! `canopy-sim samples <folder>`: sample repositories in every state, for the UI.
//! `canopy-sim run [seed] [steps]`: one simulated run, printing what it did and any broken rule.

use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("samples") => {
            let Some(folder) = args.get(1).map(PathBuf::from) else {
                return usage();
            };
            if folder.exists() {
                eprintln!("{} already exists: give a new folder", folder.display());
                std::process::exit(1);
            }
            for made in canopy_sim::samples::build(&folder) {
                println!("{}", folder.join(made).display());
            }
        }
        Some("run") => {
            let seed = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1);
            let steps = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(200);
            let result = canopy_sim::simulate(seed, steps, None);
            for line in &result.trace {
                println!("{line}");
            }
            println!("{:#?}", result.stats);
            if let Some(f) = result.failure {
                eprintln!(
                    "seed {seed}, step {} ({:?}): {}",
                    f.step, f.action.kind, f.broken
                );
                std::process::exit(1);
            }
        }
        _ => usage(),
    }
}

fn usage() {
    eprintln!("usage: canopy-sim samples <new folder> | canopy-sim run [seed] [steps]");
    std::process::exit(2);
}
