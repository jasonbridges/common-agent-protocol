#![forbid(unsafe_code)]
#![deny(
    clippy::all,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! CLI entrypoint for `cap-qualification`.

use std::fs;
use std::path::Path;
use std::process::ExitCode;

use cap_qualification::{check_mesh, normalize_cad_svg, order_facets};

fn run(args: &[String]) -> Result<(), String> {
    match args {
        [_, cmd, source, params, tokens, output] if cmd == "normalize-cad" => {
            let src = fs::read_to_string(source).map_err(|e| e.to_string())?;
            let prm = fs::read_to_string(params).map_err(|e| e.to_string())?;
            let tok = fs::read_to_string(tokens).map_err(|e| e.to_string())?;
            let svg = normalize_cad_svg(&src, &prm, &tok).map_err(|e| e.to_string())?;
            let out_path = Path::new(output);
            if let Some(parent) = out_path.parent()
                && !parent.as_os_str().is_empty()
            {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::write(out_path, svg).map_err(|e| e.to_string())?;
            Ok(())
        }
        [_, cmd, stl] if cmd == "order-facets" => {
            let content = fs::read_to_string(stl).map_err(|e| e.to_string())?;
            let ordered = order_facets(&content).map_err(|e| e.to_string())?;
            print!("{ordered}");
            Ok(())
        }
        [_, cmd, stl] if cmd == "check-mesh" => {
            let content = fs::read_to_string(stl).map_err(|e| e.to_string())?;
            let summary = check_mesh(&content).map_err(|e| e.to_string())?;
            let json = serde_json::to_string_pretty(&summary).map_err(|e| e.to_string())?;
            println!("{json}");
            Ok(())
        }
        _ => Err(
            "usage: cap-qualification <normalize-cad <src> <params> <tokens> <out> | order-facets <stl> | check-mesh <stl>>".to_owned(),
        ),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if let Err(msg) = run(&args) {
        eprintln!("qualification failed: {msg}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
