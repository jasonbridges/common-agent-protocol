//! Parity integration tests for `cap-qualification` against real exported fixtures.

use std::collections::BTreeMap;
use std::fs;

use cap_qualification::{
    QualificationError, RuntimeProfile, check_mesh, normalize_cad_svg, order_facets,
    verify_runtime_lock,
};
use serde_json::json;

#[test]
fn plate_stl_order_facets_and_check_mesh_match_receipt() {
    let stl = fs::read_to_string("docs/design-system/qualification/exports/plate.stl")
        .unwrap_or_else(|e| panic!("read plate.stl: {e}"));
    let ordered = order_facets(&stl).unwrap_or_else(|e| panic!("order_facets: {e}"));
    assert_eq!(
        ordered, stl,
        "exported plate.stl should already be canonically ordered"
    );

    let summary = check_mesh(&ordered).unwrap_or_else(|e| panic!("check_mesh: {e}"));
    assert_eq!(summary.triangles, 532);
    assert_eq!(summary.minimum_mm, [-30.0, -18.0, -1.5]);
    assert_eq!(summary.maximum_mm, [30.0, 18.0, 1.5]);
    assert_eq!(summary.volume_mm3, 6404.722705);
    assert_eq!(summary.physical_fit, "unqualified");

    // Reversing facet lines or corrupting bounding box must fail closed.
    let bad_stl = stl.replace("30 ", "31 ");
    assert!(check_mesh(&bad_stl).is_err());
}

#[test]
fn normalize_cad_matches_exported_plate_svg_and_rejects_bad_inputs() {
    let expected_svg = fs::read_to_string("docs/design-system/qualification/exports/plate.svg")
        .unwrap_or_else(|e| panic!("read plate.svg: {e}"));
    let params = fs::read_to_string("docs/design-system/qualification/fixtures/plate.json")
        .unwrap_or_else(|e| panic!("read plate.json: {e}"));
    let tokens = fs::read_to_string("docs/design-system/tokens.json")
        .unwrap_or_else(|e| panic!("read tokens.json: {e}"));

    // Extract the path `d` attribute from exported plate.svg to reconstruct raw OpenSCAD SVG.
    let d_marker = "<path d=\"";
    let d_start = expected_svg
        .find(d_marker)
        .unwrap_or_else(|| panic!("missing path d"))
        + d_marker.len();
    let d_end = expected_svg
        .get(d_start..)
        .and_then(|s| s.find('"'))
        .unwrap_or_else(|| panic!("missing closing quote"));
    let d = expected_svg
        .get(d_start..d_start + d_end)
        .unwrap_or_default();

    let raw_openscad = format!(
        "<?xml version=\"1.0\" standalone=\"no\"?>\n\
<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">\
<svg width=\"60mm\" height=\"36mm\" viewBox=\"-30 -18 60 36\" xmlns=\"http://www.w3.org/2000/svg\" version=\"1.1\">\
<title>OpenSCAD Model</title>\
<path d=\"{d}\" stroke=\"black\" fill=\"lightgray\" stroke-width=\"0.5\"/>\
</svg>"
    );

    let normalized = normalize_cad_svg(&raw_openscad, &params, &tokens)
        .unwrap_or_else(|e| panic!("normalize: {e}"));
    assert_eq!(normalized, expected_svg);

    // Reject injected ENTITY declaration
    let evil = raw_openscad.replace("<title>", "<!ENTITY x 'y'><title>");
    assert!(normalize_cad_svg(&evil, &params, &tokens).is_err());

    // Reject unqualified plate dimensions
    let bad_params = params.replace("\"width\": 60", "\"width\": 61");
    assert!(normalize_cad_svg(&raw_openscad, &bad_params, &tokens).is_err());
}

fn sample_profile() -> RuntimeProfile {
    RuntimeProfile {
        versions: BTreeMap::from([("graphviz".to_owned(), "2.43.0".to_owned())]),
        executables: BTreeMap::from([("/usr/bin/dot".to_owned(), "abc".to_owned())]),
        package_inventory_sha256: "inv".to_owned(),
        npm_lock_sha256: "npm".to_owned(),
        fonts: BTreeMap::new(),
    }
}

#[test]
fn verify_runtime_lock_enforces_exact_match() {
    let profile = sample_profile();
    let lock = json!({
        "qualified_image": "sha256:deadbeef",
        "runtime": profile,
        "replay_environment": { "LC_ALL": "C" },
    })
    .to_string();

    let env = BTreeMap::from([("LC_ALL".to_owned(), "C".to_owned())]);
    assert_eq!(
        verify_runtime_lock(&lock, &profile, "npm", &env),
        Ok("sha256:deadbeef".to_owned())
    );
    assert_eq!(
        verify_runtime_lock(&lock, &profile, "wrong", &env),
        Err(QualificationError(
            "source npm lock differs from installed tools".to_owned()
        ))
    );
    assert_eq!(
        verify_runtime_lock(&lock, &profile, "npm", &BTreeMap::new()),
        Err(QualificationError(
            "required deterministic environment setting: LC_ALL=C".to_owned()
        ))
    );
    let mismatched_env = BTreeMap::from([("LC_ALL".to_owned(), "en_US.UTF-8".to_owned())]);
    assert_eq!(
        verify_runtime_lock(&lock, &profile, "npm", &mismatched_env),
        Err(QualificationError(
            "required deterministic environment setting: LC_ALL=C".to_owned()
        ))
    );
}

#[test]
fn verify_runtime_lock_rejects_missing_or_non_object_replay_environment() {
    let profile = sample_profile();
    let env = BTreeMap::from([("LC_ALL".to_owned(), "C".to_owned())]);
    let expected_err = Err(QualificationError(
        "missing or invalid replay_environment in runtime-lock.json".to_owned(),
    ));

    let missing_lock = json!({
        "qualified_image": "sha256:deadbeef",
        "runtime": profile,
    })
    .to_string();
    assert_eq!(
        verify_runtime_lock(&missing_lock, &profile, "npm", &env),
        expected_err
    );

    for bad_value in [json!(null), json!([]), json!("LC_ALL=C"), json!(42)] {
        let lock = json!({
            "qualified_image": "sha256:deadbeef",
            "runtime": profile,
            "replay_environment": bad_value,
        })
        .to_string();
        assert_eq!(
            verify_runtime_lock(&lock, &profile, "npm", &env),
            expected_err
        );
    }
}

#[test]
fn verify_runtime_lock_rejects_non_string_replay_environment_values() {
    let profile = sample_profile();
    let env = BTreeMap::from([("LC_ALL".to_owned(), "".to_owned())]);

    for bad_value in [json!(123), json!(null), json!(true)] {
        let lock = json!({
            "qualified_image": "sha256:deadbeef",
            "runtime": profile,
            "replay_environment": { "LC_ALL": bad_value },
        })
        .to_string();
        assert_eq!(
            verify_runtime_lock(&lock, &profile, "npm", &env),
            Err(QualificationError(
                "invalid non-string replay_environment value for LC_ALL".to_owned()
            ))
        );
    }
}
