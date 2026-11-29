# ADR-0001: Native runtime

- Status: accepted

`goodtime-spec` is a new Rust runtime. It does not invoke `goodtime-go` or
`specd` CLIs and does not treat either tool as an external source of truth.
Workflow orchestration and assurance evidence share one application policy,
one transaction boundary, and one event log.
