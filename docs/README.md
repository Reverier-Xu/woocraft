# Documentation

Repository documentation lives here. New documentation must be tracked in Git;
`docs/` is intentionally not ignored.

## Layout

- `media.md`, `media-gpu.md` — media components and GPU transport.
- `audits/` — dated, read-only audit reports (`YYYY-MM-DD-<topic>.md`).
- `worklog/` — one record per completed task/change
  (`YYYY-MM-DD-<topic>.md`), using `worklog/TEMPLATE.md`.

## Traceability rule

Every future audit, refactor, bug fix or optimisation must leave a record
under `docs/`:

1. Audits and reviews go to `docs/audits/YYYY-MM-DD-<topic>.md` with scope,
   method, findings (severity + file references), and recommended order.
2. Implementation work gets a `docs/worklog/YYYY-MM-DD-<topic>.md` entry that
   links any relevant audit, lists changed areas/decisions, and records the
   verification commands and results.
3. Update an existing audit's status/checklist or add a follow-up audit entry
   when work resolves, changes, or invalidates findings; do not silently drop
   open findings.

Keep these records factual and concise: what was inspected, what changed, what
was verified, and what remains open.
