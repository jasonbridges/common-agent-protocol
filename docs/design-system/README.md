# Shared engineering documentation design system

**Status:** shared presentation and authoring standard.
**Scope:** reader-facing technical documentation, diagrams, decisions, procedures, and dated engineering reports.
**Authority:** [CORE-AGENTS.md](../../CORE-AGENTS.md) governs conflict resolution; a local accepted ADR or safety policy remains authoritative for technical content.

The purpose is to make engineering decisions, boundaries, and evidence understandable without obscuring uncertainty. Presentation is not operational authorization or proof of deployment.

## Read in this order

1. **Decision or purpose:** one plain-English sentence; identify audience and scope.
2. **Overview:** explain what the reader needs to know. Add one small figure only if it answers a useful question.
3. **Consequences:** identify what is allowed, denied, planned, unknown, or conditional.
4. **Details and evidence:** exact interfaces, requirements, procedures, trade-offs, and links to the normative source and dated verification.

Use explicit document classes: tutorials teach, how-to guides solve a task, reference specifies exact behavior, design explains structure and trade-offs, ADRs record decisions, runbooks operate or recover a capability, and dated reports summarize evidence. Avoid duplicate normative content.

Every substantial document records **status**, **qualification**, **as of**, **scope**, and **tracking** (or an explicit reason a field is inapplicable). Authority status, implementation status, delivery status and verification tier are independent. Never present a successful host test as hardware qualification. Treat historical or planned values as such.

## Shared color semantics

The versioned [tokens](tokens.json) preserve the palette from the homelab engineering design system, with the violet role generalized to isolated boundaries. Both light and dark themes must achieve normal text contrast of at least 4.5:1 and essential boundary contrast of at least 3:1.

| Role | Meaning |
| --- | --- |
| Teal | Complete or accepted **at the stated stage** |
| Blue | In flight |
| Slate | Planned or not started |
| Neutral gray | Unknown or unverified evidence (label the missing evidence) |
| Amber | Blocked |
| Red | Denied or prohibited |
| Orange | Candidate or untrusted (scope explicit) |
| Violet | Isolated boundary or namespace (not an authorization claim) |

Always pair color with text or line/shape semantics. Do not use color alone for security decisions. Never imply a later stage by painting a design teal.

## Model and review

See the [modeling playbook](modeling.md) for orthogonal routing, notation, source/export provenance, review and quantitative charts. See the [integration guide](integration.md) for project adapters and migration. The [validator](../../scripts/verify_documentation.py) provides offline checks for a configured set of documents, figure sources and exports; automated checks do not establish semantic correctness or visual inspection.

Retain one reproducible source, renderer version and pinned environment, generation instructions, source/output hashes, a readable text alternative, and dated manual QA. For multiple-source generated figures, record all generation inputs. Mechanical CAD outputs additionally need units, dimensions, revision, orientation and physical-fit evidence separately; a valid export is not a successful test print.

## Authoring resources

- [Technical documentation](../../skills/technical-documentation/SKILL.md)
- [Architecture decision records](../../skills/adr-authoring/SKILL.md)
- [Engineering diagrams](../../skills/engineering-diagrams/SKILL.md)
- [Operational runbooks](../../skills/operational-runbook/SKILL.md)
- [Engineering portfolio reports](../../skills/engineering-portfolio-report/SKILL.md)
- [Templates](../../templates/documentation/README.md)
- [Real-renderer qualification, replay and consumer example](qualification/README.md)

Provenance: generalized from the homelab-infra design system at commit [dbeb1638](https://github.com/jasonbridges/homelab-infra/tree/dbeb1638cdae2bf0b9da670480a34af4408b7683/docs/design-system); the operational and code-quality standards are delivered by CAP #7. Repository-specific trust policies and deployment claims are deliberately not inherited.
