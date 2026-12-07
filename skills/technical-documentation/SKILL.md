---
name: technical-documentation
description: Author, audit or migrate engineering documentation with clear authority, accessible structure, traceable source and honest verification evidence.
---

# Technical documentation

1. Load local agent instructions, issue scope, accepted ADRs and source contracts. Check conflicting or stale claims before editing; never silently resolve normative conflicts.
2. Identify audience and document class. Use the [shared design system](../../docs/design-system/README.md) and [technical template](../../templates/documentation/technical-document.md). Lead with purpose and result, not implementation history.
3. Record status, qualification, as-of date, scope and tracking; separate planned, accepted, source-implemented and independently qualified states. Cite exact source paths, commits, tests, run IDs and dated evidence where available; mark unknown/unrun explicitly.
4. Use stable headings, relative links, concise examples, reference tables for exact contracts, and a central index. Keep one canonical source; redirect obsolete paths rather than copy contradictory procedures. Do not alter byte contracts or safety boundaries for editorial consistency.
5. Add question-specific visuals only when useful. Follow the [diagram skill](../engineering-diagrams/SKILL.md). Use the [ADR skill](../adr-authoring/SKILL.md) for decisions and [runbook skill](../operational-runbook/SKILL.md) for operational procedures.
6. Verify links, anchors, index coverage, examples and affected repository checks. Document exact commands, results and limitations. Review at reading width; obtain appropriate independent review through the local PR contract.

For migration, inventory every first-party document and figure, assign owners and document exclusions, then reconcile the final merged tree. Never claim the migration is complete until the repository gate and independent review evidence support it.
