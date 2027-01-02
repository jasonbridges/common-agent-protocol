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

use cap_report::{ReportTheme, chart_svg, render_html, validate_snapshot};
use serde_json::Value;

fn usage() {
    eprintln!(
        "usage:\n  cap-report validate <snapshot.json>\n  cap-report render <snapshot.json> --output <report.html> [--chart-output <chart.svg>] [--previous <prev.json>] [--theme <theme-tokens.json>] [--tokens <tokens.json>]"
    );
}

fn load_json(path: &PathBuf) -> Result<Value, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    serde_json::from_str(&raw).map_err(|e| format!("invalid JSON {}: {e}", path.display()))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        usage();
        return ExitCode::FAILURE;
    };
    match cmd {
        "validate" => {
            let Some(snap_path) = args.get(1).map(PathBuf::from) else {
                usage();
                return ExitCode::FAILURE;
            };
            let data = match load_json(&snap_path) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("FAILED: {e}");
                    return ExitCode::FAILURE;
                }
            };
            match validate_snapshot(&data) {
                Ok(warnings) => {
                    let projects = data
                        .get("projects")
                        .and_then(Value::as_array)
                        .map_or(0, Vec::len);
                    let items: usize =
                        data.get("projects")
                            .and_then(Value::as_array)
                            .map_or(0, |ps| {
                                ps.iter()
                                    .map(|p| {
                                        p.get("work_items")
                                            .and_then(Value::as_array)
                                            .map_or(0, Vec::len)
                                    })
                                    .sum()
                            });
                    println!("PASS: {projects} projects, {items} items; evidence checked");
                    for w in warnings {
                        println!("WARNING: {w}");
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("FAILED: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        "render" => {
            let Some(snap_path) = args.get(1).map(PathBuf::from) else {
                usage();
                return ExitCode::FAILURE;
            };
            let mut output: Option<PathBuf> = None;
            let mut chart_output: Option<PathBuf> = None;
            let mut previous: Option<PathBuf> = None;
            let mut theme_path =
                PathBuf::from("skills/engineering-portfolio-report/assets/theme-tokens.json");
            let mut tokens_path = PathBuf::from("docs/design-system/tokens.json");

            let mut i = 2usize;
            while let Some(arg) = args.get(i) {
                match arg.as_str() {
                    "--output" => {
                        output = args.get(i + 1).map(PathBuf::from);
                        i += 2;
                    }
                    "--chart-output" => {
                        chart_output = args.get(i + 1).map(PathBuf::from);
                        i += 2;
                    }
                    "--previous" => {
                        previous = args.get(i + 1).map(PathBuf::from);
                        i += 2;
                    }
                    "--theme" => {
                        if let Some(v) = args.get(i + 1) {
                            theme_path = PathBuf::from(v);
                        }
                        i += 2;
                    }
                    "--tokens" => {
                        if let Some(v) = args.get(i + 1) {
                            tokens_path = PathBuf::from(v);
                        }
                        i += 2;
                    }
                    _ => {
                        usage();
                        return ExitCode::FAILURE;
                    }
                }
            }
            let Some(out_path) = output else {
                usage();
                return ExitCode::FAILURE;
            };
            let data = match load_json(&snap_path) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("FAILED: {e}");
                    return ExitCode::FAILURE;
                }
            };
            if let Err(e) = validate_snapshot(&data) {
                eprintln!("FAILED: {e}");
                return ExitCode::FAILURE;
            }
            let prev = match previous {
                Some(ref p) => {
                    let v = match load_json(p) {
                        Ok(v) => v,
                        Err(e) => {
                            eprintln!("FAILED: {e}");
                            return ExitCode::FAILURE;
                        }
                    };
                    if let Err(e) = validate_snapshot(&v) {
                        eprintln!("FAILED: {e}");
                        return ExitCode::FAILURE;
                    }
                    Some(v)
                }
                None => None,
            };
            let theme = match ReportTheme::load(&theme_path, &tokens_path) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("FAILED: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let html = render_html(&data, prev.as_ref(), &theme);
            if let Some(parent) = out_path.parent()
                && !parent.as_os_str().is_empty()
            {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Err(e) = std::fs::write(&out_path, html) {
                eprintln!("FAILED: {e}");
                return ExitCode::FAILURE;
            }
            if let Some(ref cpath) = chart_output {
                if let Some(parent) = cpath.parent()
                    && !parent.as_os_str().is_empty()
                {
                    let _ = std::fs::create_dir_all(parent);
                }
                if let Err(e) = std::fs::write(cpath, format!("{}\n", chart_svg(&data, &theme))) {
                    eprintln!("FAILED: {e}");
                    return ExitCode::FAILURE;
                }
            }
            println!("PASS: rendered {} PDF (not requested)", out_path.display());
            ExitCode::SUCCESS
        }
        _ => {
            usage();
            ExitCode::FAILURE
        }
    }
}
