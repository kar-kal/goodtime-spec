# Nexus declaration format

The initial Nexus profile is deliberately small and line-oriented. Strings are
JSON-quoted; lists are comma-separated.

```text
schema goodtime-spec/run/v1
run id=001-demo name="Demo" kind=code profile=standard workspace="." created="2026-01-01T00:00:00Z"
requirement id=FR-001 text="System SHALL ..." priority=P1 clarified=false
scenario id=FR-001-S01 requirement=FR-001 given="..." when="..." then="..."
node id=N-001 text="Implement ..." implements=FR-001 artifact="app.py" depends_on= owner=object
test id=TEST-001 text="..." node=N-001 verifies=FR-001 scenarios=FR-001-S01 runner=unittest file="tests/test_demo.py" selector= external=false custom_argv=[]
gate id=G-001 node=N-001 operation=deploy scope=production
policy allow_custom_runner="false" allow_external_tests="false" require_test_file="true"
scope include="*" exclude="" reinclude=""
delivery final_artifacts=app.py global_acceptance="all scenarios pass" non_goals= constraints= reversibility=local
```

Unknown declarations, duplicate ids, dangling references, invalid transitions,
and schema drift are rejected. Empty optional fields serialize as absent values.
