# Schema migration

Normal reads accept only the current run schema (`goodtime-spec/run/v1`) and
event container schema (`goodtime-spec/events/v2`). The event file begins with a
JSON header containing schema and run id; subsequent lines are hash-chained event
rows.

Early artifacts used `goodtime-spec/run/v0` and a headerless event file. They are
rejected until explicitly migrated:

```bash
gts migrate --dry-run
gts migrate --backup
```

Dry-run writes nothing. A real migration:

- materializes default-deny execution policy and default evidence scope;
- prepends the event schema/run header;
- preserves every event row byte-for-byte;
- revalidates the event hash chain;
- commits both files through the durable transaction journal;
- optionally stores the original bytes under `.goodtime/backups/`.

Unknown schemas are rejected. Restoring a backup returns the workspace to the old
schema, which must be migrated again before normal reads resume.
