---
name: adr-authoring
description: Write or amend architecture decision records with explicit alternatives, authority, consequences, risks, evidence, and supersession.
---

# ADR authoring

- Load accepted decisions and requirements in the affected scope; establish the question that requires an explicit decision. Do not use a new ADR to hide an unresolved conflict.
- Use the local naming/numbering convention and [ADR template](../../templates/documentation/adr.md). State the decision in one sentence, status (proposed/accepted/rejected/superseded), date, scope, tracking and qualification separately.
- Describe problem, constraints, alternatives (including the status quo), trade-offs, selected decision, invariants, consequences, risks, security/safety impact, migration, rollback and exit/verification gates. Mark owners and open questions where appropriate.
- Link prior decisions and distinguish what is superseded from what remains authoritative. Link to versioned specs and tests, rather than copying exact wire or schema definitions into a divergent page.
- Use [engineering diagrams](../engineering-diagrams/SKILL.md) to answer separate topology, trust, sequence and lifecycle questions. Never redraw an accepted denied interaction as allowed.
- Record actual evidence with source and date; accepted does not mean deployed or qualified. Check links, index, applicable tests and review policy. Changes to normative decisions require explicit review; editorial cleanup must not silently change semantics.
