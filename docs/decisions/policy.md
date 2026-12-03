# Decision policy

A decision is not accepted because it sounds reasonable. It is accepted only
when its assumptions are explicit, its alternatives are recorded, and its
validation can fail.

## Required ADR contract

Every architecture decision record under `docs/adr/` must contain:

1. A stable `ADR-NNNN` identifier.
2. Status, date, and current validation state.
3. Context and the problem being solved.
4. At least two genuine alternatives, including the cost of the rejected ones.
5. One unambiguous decision.
6. Assumptions that could make the decision wrong.
7. Positive and negative consequences.
8. A validation table with observable checks and evidence.
9. Revisit triggers and a rollback or replacement path.

Validation states are `PASS`, `FAIL`, or `OPEN`. `PASS` means the stated
claim has current executable or review evidence. It does not mean the decision
is permanent.

## Stage gates

A stage advances only when:

- every decision owned by the stage is PASS or has an explicitly accepted OPEN
  risk;
- all executable checks pass;
- failure injection and adversarial cases are covered;
- public claims match actual behavior;
- unresolved risks have an owner and a revisit trigger.

A failed gate blocks the dependent stage. Schedule pressure is not evidence.

## Review cadence

- Every PR: decision impact check.
- Every stage transition: full decision audit.
- Every schema or policy change: ADR update in the same commit.
- Every incident: identify which assumption failed and update the ADR.

## Decision register

`docs/DECISION_REGISTER.md` is the index. ADRs own the reasoning; the register
owns only status and evidence pointers.
