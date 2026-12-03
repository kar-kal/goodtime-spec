# Architecture decision records

This directory is the immutable decision log. The canonical status index is
[`../decisions/register.md`](../decisions/register.md); current design summaries
live in [`../README.md`](../README.md).

## How to use

1. Find the ADR in the generated register.
2. Read the ADR for alternatives, assumptions, validation, and rollback.
3. Read the owning concept document for current behavior.
4. Treat accepted ADRs as history: supersede with a new ADR, do not rewrite.

## Adding a decision

1. Copy the contract in `../decisions/policy.md`.
2. Add `docs/adr/NNNN-title.md` with Status, Date, Validation, and all
   required sections.
3. Run `python3 tools/gen_decisions.py --write`.
4. Run `./tools/verify.sh --docs`.

Do not edit `docs/decisions/register.md` by hand.
