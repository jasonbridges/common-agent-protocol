//! Positive and negative controls ported from `tests/test_documentation_design_system.py`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use cap_verify_docs::{
    check_svg_str, check_tokens_str, contrast, digest, markdown_anchors, markdown_targets, verify,
};
use serde_json::{Value, json};

const SAFE_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" role="img" aria-labelledby="t d" viewBox="0 0 100 50">
<title id="t">Synthetic diagram</title><desc id="d">A node with a boundary.</desc>
<rect x="1" y="1" width="98" height="48" fill="#DDF4EA" stroke="#1F7055"/>
<text x="10" y="25" font-size="14" fill="#15523E">Node</text></svg>
"##;

const TOKENS_JSON: &str = r##"{
  "$schema": "cap-docs-colors/v1",
  "minimum_contrast": {"text": 4.5, "boundary": 3.0},
  "themes": {
    "light": {
      "canvas": "#FFFFFF", "text": "#1C2B3C", "line": "#40546D",
      "complete": {"background": "#DDF4EA", "text": "#15523E", "border": "#1F7055"},
      "in_flight": {"background": "#E4EEFF", "text": "#193E78", "border": "#315A99"},
      "planned": {"background": "#E9EDF2", "text": "#354659", "border": "#516276"},
      "blocked": {"background": "#FFF1D2", "text": "#775000", "border": "#94620D"},
      "denied": {"background": "#FCE7E6", "text": "#85272A", "border": "#A33033"},
      "candidate": {"background": "#FFEAD9", "text": "#823900", "border": "#9C4D13"},
      "isolated": {"background": "#EFE6FF", "text": "#55357D", "border": "#7150A2"},
      "unknown": {"background": "#F1F5F9", "text": "#475569", "border": "#64748B"}
    },
    "dark": {
      "canvas": "#111926", "text": "#F0F3F8", "line": "#C6D1E0",
      "complete": {"background": "#183D32", "text": "#D2FCE7", "border": "#64C7A1"},
      "in_flight": {"background": "#1B3458", "text": "#E1ECFF", "border": "#8AB5EE"},
      "planned": {"background": "#303B4A", "text": "#EFF4F9", "border": "#BBC8D6"},
      "blocked": {"background": "#49351D", "text": "#FFF0CA", "border": "#E5B961"},
      "denied": {"background": "#48282C", "text": "#FFE5E6", "border": "#F29DA4"},
      "candidate": {"background": "#4A2F20", "text": "#FFE8D5", "border": "#FFB282"},
      "isolated": {"background": "#392B52", "text": "#F1E5FF", "border": "#C4A1F0"},
      "unknown": {"background": "#243142", "text": "#DCE5EF", "border": "#94A3B8"}
    }
  }
}"##;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "cap_verify_docs_{label}_{}_{id}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create tempdir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_file(root: &Path, rel: &str, content: &str) {
    let dest = root.join(rel);
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).expect("mkdir");
    }
    std::fs::write(dest, content).expect("write");
}

fn setup_fixture(temp: &TempDir) -> (PathBuf, PathBuf, Value) {
    let root = temp.path().join("consumer");
    std::fs::create_dir_all(&root).expect("root");
    write_file(
        &root,
        "docs/INDEX.md",
        "# Documentation\n\n[Architecture][arch]\n\n[arch]: architecture.md#overview\n",
    );
    write_file(
        &root,
        "docs/architecture.md",
        "# Architecture\n\n- **Status:** Accepted\n- **Qualification:** Source-only\n\
         - **As of:** 2026-12-07\n- **Scope:** Synthetic fixture\n\
         - **Tracking:** `#42`\n\n## Overview\n[Return](INDEX.md#documentation)\n",
    );
    write_file(&root, "figures/flow.dot", "digraph example { a -> b }\n");
    write_file(&root, "figures/tool.lock", "graphviz=2.42.4\n");
    write_file(&root, "figures/flow.svg", SAFE_SVG);
    let tokens_path = temp.path().join("tokens.json");
    std::fs::write(&tokens_path, TOKENS_JSON).expect("tokens");

    let dot_sha = digest(&root.join("figures/flow.dot")).expect("dot sha");
    let lock_sha = digest(&root.join("figures/tool.lock")).expect("lock sha");
    let svg_sha = digest(&root.join("figures/flow.svg")).expect("svg sha");
    let manifest = json!({
        "schema": "cap-documentation/v1",
        "document_globs": ["docs/*.md"],
        "metadata_globs": ["docs/architecture.md"],
        "index_globs": ["docs/*.md"],
        "indexes": ["docs/INDEX.md"],
        "figure_globs": ["figures/*.dot", "figures/*.svg", "figures/*.lock"],
        "figures": [{
            "id": "flow",
            "model": "C4-container",
            "level": "container",
            "question": "What is in the system?",
            "description": "Synthetic node and boundary.",
            "legend": "Rectangle is a node.",
            "as_of": "2026-12-07",
            "authority": "Accepted synthetic design",
            "qualification": "Source only",
            "references": ["docs/architecture.md#overview"],
            "sources": [
                {"path": "figures/flow.dot", "sha256": dot_sha},
                {"path": "figures/tool.lock", "sha256": lock_sha}
            ],
            "outputs": [{"path": "figures/flow.svg", "sha256": svg_sha, "format": "svg"}],
            "renderer": {
                "name": "Graphviz",
                "version": "2.42.4",
                "environment": "figures/tool.lock",
                "instructions": "Run isolated renderer."
            },
            "manual_qa": {"status": "pending"}
        }]
    });
    (root, tokens_path, manifest)
}

fn run_check(
    root: &Path,
    tokens: &Path,
    manifest: &Value,
    replay: Option<&Path>,
    manual_qa: bool,
) -> Result<(usize, usize), cap_verify_docs::ValidationError> {
    let manifest_path = root.join("manifest.json");
    std::fs::write(
        &manifest_path,
        serde_json::to_string(manifest).expect("json"),
    )
    .expect("w");
    verify(root, &manifest_path, tokens, replay, manual_qa)
}

#[test]
fn tokens_contrast_checks_pass_and_reject_low_contrast() {
    assert!((contrast("#000000", "#FFFFFF").expect("c") - 21.0).abs() < 1e-9);
    assert!(check_tokens_str(TOKENS_JSON).is_ok());
    let bad = TOKENS_JSON.replace("#15523E", "#DDF4EA");
    assert!(check_tokens_str(&bad).is_err());
}

#[test]
fn static_and_exact_independent_replay() {
    let temp = TempDir::new("replay");
    let (root, tokens, manifest) = setup_fixture(&temp);
    assert_eq!(
        run_check(&root, &tokens, &manifest, None, false),
        Ok((2, 1))
    );

    let replay = temp.path().join("replay");
    std::fs::create_dir_all(replay.join("figures")).expect("mkdir");
    std::fs::copy(
        root.join("figures/flow.svg"),
        replay.join("figures/flow.svg"),
    )
    .expect("copy");
    assert_eq!(
        run_check(&root, &tokens, &manifest, Some(&replay), false),
        Ok((2, 1))
    );

    std::fs::write(replay.join("figures/flow.svg"), "changed").expect("tamper");
    let err = run_check(&root, &tokens, &manifest, Some(&replay), false).expect_err("mismatch");
    assert!(err.0.contains("non-reproducible output"), "{err}");

    // Manual QA gate fails when pending.
    let qa_err = run_check(&root, &tokens, &manifest, None, true).expect_err("qa");
    assert!(qa_err.0.contains("manual QA not passed"), "{qa_err}");
}

#[test]
fn drift_orphan_and_duplicate_output_rejected() {
    let temp = TempDir::new("drift");
    let (root, tokens, mut manifest) = setup_fixture(&temp);
    write_file(&root, "figures/flow.dot", "digraph example { b -> a }\n");
    let err = run_check(&root, &tokens, &manifest, None, false).expect_err("stale");
    assert!(err.0.contains("stale sha256"), "{err}");

    let dot_sha = digest(&root.join("figures/flow.dot")).expect("sha");
    manifest["figures"][0]["sources"][0]["sha256"] = Value::String(dot_sha);
    write_file(&root, "figures/orphan.svg", SAFE_SVG);
    let err2 = run_check(&root, &tokens, &manifest, None, false).expect_err("orphan");
    assert!(err2.0.contains("unmanifested figure paths"), "{err2}");
    std::fs::remove_file(root.join("figures/orphan.svg")).expect("rm");

    let mut dup = manifest["figures"][0].clone();
    dup["id"] = json!("another");
    manifest["figures"].as_array_mut().expect("arr").push(dup);
    let err3 = run_check(&root, &tokens, &manifest, None, false).expect_err("dup");
    assert!(err3.0.contains("duplicate figure output"), "{err3}");
}

#[test]
fn svg_allowlist_and_accessibility_enforcement() {
    assert!(check_svg_str(SAFE_SVG).is_ok());
    let dtd = format!("<!DOCTYPE svg SYSTEM \"x\">\n{SAFE_SVG}");
    assert!(check_svg_str(&dtd).is_err());
    let pi = format!("<?xml-stylesheet type=\"text/xsl\" href=\"a.xsl\"?>\n{SAFE_SVG}");
    assert!(check_svg_str(&pi).is_err());
    let script = SAFE_SVG.replace("</svg>", "<script>alert(1)</script></svg>");
    assert!(check_svg_str(&script).is_err());
    let tiny = SAFE_SVG.replace("font-size=\"14\"", "font-size=\"10\"");
    assert!(check_svg_str(&tiny).is_err());
    let bad_paint = SAFE_SVG.replace("fill=\"#DDF4EA\"", "fill=\"url(#x)\"");
    assert!(check_svg_str(&bad_paint).is_err());
    let empty_desc = SAFE_SVG.replace("A node with a boundary.", "   ");
    assert!(check_svg_str(&empty_desc).is_err());
}

#[test]
fn markdown_links_fences_comments_and_anchors() {
    for sample in [
        "[![Alt](../docs/architecture.md)](missing.svg)",
        "[text [nested] text](missing.svg)",
        "[wrapped\ntext](missing.svg)",
        "```one line```\n[later](missing.svg)",
    ] {
        let (_, used) = markdown_targets(sample).expect("targets");
        assert!(used.contains(&"missing.svg".to_string()), "sample={sample}");
    }
    for ignored in [
        "\\[not a link](missing.svg)",
        "`[code](missing.svg)`",
        "<!-- [comment](missing.svg) -->",
        "[open\n\nnext](missing.svg)",
    ] {
        let (_, used) = markdown_targets(ignored).expect("targets");
        assert!(used.is_empty(), "ignored={ignored} used={used:?}");
    }
    let anchors = markdown_anchors(
        "# Title\n## `Code` Heading\n## Title\n<a id=\"custom\"></a>\n<!-- ## Hidden -->\n",
    );
    assert!(anchors.contains("title"));
    assert!(anchors.contains("title-1"));
    assert!(anchors.contains("code-heading"));
    assert!(anchors.contains("custom"));
    assert!(!anchors.contains("hidden"));
}

#[test]
fn missing_metadata_and_fenced_fake_metadata_rejected() {
    let temp = TempDir::new("meta");
    let (root, tokens, manifest) = setup_fixture(&temp);
    let arch = root.join("docs/architecture.md");
    let orig = std::fs::read_to_string(&arch).expect("read");
    let without = orig.replace("- **Qualification:** Source-only\n", "")
        + "\n~~~md\nQualification: Fake\n[fake](missing.md)\n~~~\n";
    std::fs::write(&arch, without).expect("write");
    let err = run_check(&root, &tokens, &manifest, None, false).expect_err("missing meta");
    assert!(err.0.contains("missing metadata qualification"), "{err}");
}
