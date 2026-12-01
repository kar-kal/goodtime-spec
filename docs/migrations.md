# Schema migration

Normal reads accept only the current run schema (`goodtime-spec/run/v1`) and
event container schema (`goodtime-spec/events/v3`). The event file begins with a
JSON header containing schema and run id; subsequent lines are hash-chained event
rows. In v3 the run id is part of every event hash.

Early artifacts used `goodtime-spec/run/v0`, headerless event files, or
`goodtime-spec/events/v1`/`v2`. They are rejected until explicitly migrated:

```bash
gts migrate --dry-run
gts migrate --backup
```

Dry-run writes nothing. A real migration:

- materializes default-deny execution policy and default evidence scope;
- converts the event container to v3;
- preserves event payloads, actors, timestamps, and operation ids;
- rewrites event hashes for v2 and earlier because the run id is now part of the
  hash input; the old chain is validated before rewriting;
- commits both files through the durable transaction journal;
- optionally stores the original bytes under `.goodtime/backups/`.

Unknown schemas are rejected. Restoring a backup returns the workspace to the old
schema, which must be migrated again before normal reads resume.
