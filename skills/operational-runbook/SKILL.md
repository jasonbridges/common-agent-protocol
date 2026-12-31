---
name: operational-runbook
description: Author operator, recovery, rollback, bring-up and break-glass procedures that distinguish healthy from unsafe and preserve evidence and state.
---

# Operational runbook

The [operational documentation standard](../../docs/operational-documentation-standard.md) is normative guidance for the ten required sections. Use the [runbook template](../../templates/documentation/runbook.md); do not create competing definitions.

Load the local agent contract, accepted architecture, scope and security/safety rules. State prerequisites, authorization boundaries, destructive effects and dependencies including the failure of ordinary dependencies. Identify exact expected healthy/degraded/unsafe signals before providing normal steps.

Write copyable, bounded commands or procedures that fail safely. Identify precise rollback triggers and restoration version, ordering, persistent-state compatibility, preservation/loss, and positive/negative post-recovery verification. Include escalation and reconciliation of any break-glass action to managed state. Do not embed secrets or instruct unauthorized live mutation.

For hardware bring-up, distinguish emulator and physical steps, label power/voltage/connector constraints, and require dated observations and operator receipts. Do not infer actual silicon or RF qualification from a simulation, a printed drawing, or a repository test. Mark inapplicable sections with a reason rather than silently omit them.

Validate source references and examples with safe non-destructive checks where possible. Record what was and was not run, and the local evidence tier. A documentation review is not authorization to flash, deploy, rotate keys or perform a destructive recovery drill.
