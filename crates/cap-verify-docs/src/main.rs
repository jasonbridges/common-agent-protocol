#![forbid(unsafe_code)]
#![deny(
    clippy::all,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::PathBuf;
use std::process::ExitCode;

use cap_verify_docs::{check_tokens, verify};

fn usage() {
    eprintln!(
        "usage: cap-verify-docs --root <DIR> --manifest <PATH> [--tokens <PATH>] [--replay-dir <DIR>] [--require-manual-qa]\n\
         or:    cap-verify-docs --check-tokens <PATH>"
    );
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut root: Option<PathBuf> = None;
    let mut manifest: Option<PathBuf> = None;
    let mut tokens: Option<PathBuf> = None;
    let mut replay: Option<PathBuf> = None;
    let mut require_manual_qa = false;
    let mut tokens_only: Option<PathBuf> = None;

    let mut i = 0usize;
    while let Some(arg) = args.get(i) {
        match arg.as_str() {
            "--root" => {
                let Some(v) = args.get(i + 1) else {
                    usage();
                    return ExitCode::FAILURE;
                };
                root = Some(PathBuf::from(v));
                i += 2;
            }
            "--manifest" => {
                let Some(v) = args.get(i + 1) else {
                    usage();
                    return ExitCode::FAILURE;
                };
                manifest = Some(PathBuf::from(v));
                i += 2;
            }
            "--tokens" => {
                let Some(v) = args.get(i + 1) else {
                    usage();
                    return ExitCode::FAILURE;
                };
                tokens = Some(PathBuf::from(v));
                i += 2;
            }
            "--replay-dir" => {
                let Some(v) = args.get(i + 1) else {
                    usage();
                    return ExitCode::FAILURE;
                };
                replay = Some(PathBuf::from(v));
                i += 2;
            }
            "--check-tokens" => {
                let Some(v) = args.get(i + 1) else {
                    usage();
                    return ExitCode::FAILURE;
                };
                tokens_only = Some(PathBuf::from(v));
                i += 2;
            }
            "--require-manual-qa" => {
                require_manual_qa = true;
                i += 1;
            }
            "-h" | "--help" => {
                usage();
                return ExitCode::SUCCESS;
            }
            _ => {
                usage();
                return ExitCode::FAILURE;
            }
        }
    }

    if let Some(tok_path) = tokens_only {
        return match check_tokens(&tok_path) {
            Ok(()) => {
                println!("OK: shared token contrast verified");
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("documentation verification failed: {err}");
                ExitCode::FAILURE
            }
        };
    }

    let (Some(root_dir), Some(manifest_arg)) = (root, manifest) else {
        usage();
        return ExitCode::FAILURE;
    };
    let manifest_path = if manifest_arg.is_absolute() {
        manifest_arg
    } else {
        root_dir.join(manifest_arg)
    };
    let tokens_path = tokens.unwrap_or_else(|| {
        let local = root_dir.join("docs/design-system/tokens.json");
        if local.is_file() {
            local
        } else {
            PathBuf::from("docs/design-system/tokens.json")
        }
    });

    match verify(
        &root_dir,
        &manifest_path,
        &tokens_path,
        replay.as_deref(),
        require_manual_qa,
    ) {
        Ok((docs, figures)) => {
            println!("OK: {docs} documents, {figures} figure records, shared token contrast");
            println!(
                "{}",
                if replay.is_some() {
                    "Replay: exact output bytes compared"
                } else {
                    "Replay: not performed (static hashes only)"
                }
            );
            println!("Manual QA: declarations checked; independent inspection is not automated");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("documentation verification failed: {err}");
            ExitCode::FAILURE
        }
    }
}
