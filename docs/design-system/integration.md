# Consuming the documentation standards

1. Read the local agent contract and the accepted ADRs. Adopt CAP at a reviewed commit using the normal submodule workflow; do not pull unreviewed floating standards during CI.
2. Inventory first-party Markdown, component READMEs, figures and CAD/generator/export inputs. Classify authority, evidence level, existing checks, owner and gaps. Document exclusions with rationale. Assign owners and sequence shared files.
3. Add a local adapter that maps actual repository document paths, accepted evidence tiers, safety requirements, mechanical units/constraints and local review policy to CAP's shared presentation rules. Keep local technical authority local. Do not duplicate CAP guidance merely to change paths.
4. Use the shared [templates](../../templates/documentation/README.md) and [skills](../../skills/README.md). Migrate by reviewable document family; preserve anchors and accepted technical meaning. Escalate contradictions instead of silently revising an ADR.
5. Copy the [manifest template](../../templates/documentation/manifest.json) to a consumer-owned path, choose real globs and indexes, and record each migrated figure and its reproduction instructions. Do not use an empty manifest as a qualification claim.
6. Run the pinned validator from the consuming repository root:

~~~sh
python3 .agents/scripts/verify_documentation.py --root . --manifest docs/design-system/manifest.json
# A separately configured isolated render job creates an exact mirror of declared exports.
python3 .agents/scripts/verify_documentation.py --root . --manifest docs/design-system/manifest.json --replay-dir "$REPLAY_ROOT" --require-manual-qa
~~~

For Bazel, wrap the same offline invocation in a test or executable with declared validator, manifest, tokens, documents, source/output artifacts and any referenced local files as runfiles. Resolve the consumer root through its runfiles layout; do not assume host cwd or absolute workstation paths. Keep replay rendering a separate pinned action with all tools/inputs declared and no network or undeclared writes. Integrate into the existing exact-head CI gate; verify the workflow actually runs and fails on a negative fixture. A passing local command is not proof of CI deployment.

### Example adapter: embedded system

A Periscope-like consumer would keep accepted boot and radio ADRs, byte-layout specifications, safety boundaries and its locally accepted evidence levels authoritative. Select `docs/adr/**/*.md`, `docs/architecture/**/*.md`, component README paths and the local documentation index as migration scopes. Add its hardware assembly drawings and generators only after their owners merge; state millimeters, fasteners, clearance, revision, assembly order, and unverified physical fit. Do not infer real silicon from QEMU or source validation. Retain the existing C formatting, build, simulation and hardware gates. The shared validator is an additional documentation check, not a replacement.

A service/infrastructure consumer would instead map its deployed-state and recovery drill evidence, trust policies, runbooks and component indexes. An accepted diagram does not grant network or service authorization.

### Closeout

Re-inventory the actual merged tree, including new files since baseline; reconcile coverage and every exception. Require full-width/800px visual QA receipts, pinned replay, and source/evidence traceability for all migrated figures. Remove temporary exemptions after remediation. Publish a dated closeout with actual exact-head results and remaining limits. Keep historical snapshots immutable.

## Qualified reference package

The [real-renderer package](qualification/README.md) exercises pinned Graphviz, Mermaid CLI and OpenSCAD exports against the unchanged strict checker, with exact replay and individual full-width/800px/print QA. Its fixtures and bounded normalization profiles demonstrate source/export closure; they are not a guarantee that every notation or arbitrary CAD input is supported.

The [actual Periscope consumer receipt](qualification/consumer-example.md) validates four packages in immutable main `7ae6fbc777d9bf9cda3deb853b6f67d019b5a90d`, including 45 documents and comparison of 57 SVG/19 STL outputs with existing independent replay mirrors. The recorded consumer gitlink remains `a16633b808faec2d33c1b41e031d716b30b0ba42`. Candidate-checker compatibility, reviewed CAP adoption, stricter consumer coverage, hosted CI and physical qualification are separate gates. Do not advance a consumer pin based only on this receipt.
