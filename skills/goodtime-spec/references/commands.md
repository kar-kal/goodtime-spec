# gts CLI Command Reference

All mutating commands require `--actor <meta|object|review|operator> --actor-session <id>`
(and optionally `--capability <token>`). Global flags include
`--root <dir>`, `--json`, and `--operation-id <id>`.

## Install and independent verification

- `install.sh` installs `gts`, `gts-verify`, `gts-identity`, `gts-worker`, the skill, and the OpenCode adapter.
- `gts opencode install [--global] [--config <PATH>] [--adapter <PATH>] [--binary <PATH>] [--dry-run]` merges only the plugin into the OpenCode config and writes a `.bak` backup. `--global` omits `workspace` so the adapter follows each session directory; no OpenCode agent is created.
- `gts-verify <bundle-dir|archive> --root <workspace> [--checkpoint <json>] [--witness <json> ...] [--witness-threshold <n>]`
- `gts-identity keygen --private <pk8.pem> --public <spki.pem>`
- `gts-identity sign-review --key <pk8.pem> --claim <claim.json> --out <review.json>`

## Setup & Declarations (`meta` / `operator`)

- `gts --version`
- `gts init --name <NAME> --kind <code|docs|research|operation> --profile <light|standard|strict>`
- `gts req add --text <TEXT> --priority <P1|P2|P3>`
- `gts req clarify <FR-ID> --question <Q> --answer <A>`
- `gts scenario add --requirement <FR-ID> --given <G> --when <W> --then <T>`
- `gts node add --text <TEXT> --implements <FR-IDS> [--artifact <PATH>] [--depends-on <NODE-IDS>]`
- `gts test add --text <TEXT> [--node <NODE-ID>] --verifies <FR-IDS> [--scenario <SCENARIO-IDS>] --runner <unittest|pytest|go|node|custom> [--file <PATH>] [--selector <SEL>] [--external] [--custom-argv <JSON>] [--timeout <SECS>]`
- `gts gate add --node <NODE-ID> --operation <OP> --scope <SCOPE>`
- `gts delivery set --final-artifacts <PATHS> --global-acceptance <TEXT> [--non-goals <TEXT>] [--constraints <TEXT>] [--reversibility <TEXT>]`
- `gts policy set <allow-custom-runner|allow-external-tests|require-test-file> <true|false>`
- `gts scope set [--include <GLOBS>] [--exclude <GLOBS>] [--reinclude <GLOBS>]`

## Worktree Isolation (`meta` / `operator`)

- `gts worktree allocate <NODE-ID> --session <SESSION-ID>`
- `gts worktree sync <NODE-ID> --session <SESSION-ID>`
- `gts worktree reconcile <NODE-ID> --session <SESSION-ID> [--strategy <manual|ours|theirs>]`

## Production & Effect Proxy (`object` / `meta` / `operator`)

- `gts start <NODE-ID>` (`object`)
- `gts produce <NODE-ID>` (`object`)
- `gts retry <NODE-ID>` (`object`)
- `gts block <NODE-ID> --reason <TEXT>`
- `gts effect prepare <NODE-ID> --argv <JSON_ARRAY> --rollback <HINT> [--timeout <SECONDS>]`
- `gts effect execute <EFF-ID> --digest <SHA256> --gate <GATE-ID>` (`operator` / `meta`)

## Assurance, Evidence & Review (`review` / `meta` / `operator`)

- `gts red <TEST-ID>`
- `gts observe <TEST-ID>`
- `gts semantic run --argv <JSON_ARRAY> --report <PATH> [--timeout <SECS>]`
- `gts semantic record --report <PATH>`
- `gts semantic review <PROVIDER> --mutant <ID> --as <accepted|equivalent|test_gap|unknown> --reason <TEXT> --reviewed-by <NAME>`
- `gts semantic exempt --frs <FR-IDS> --reason <TEXT> --owner <NAME>`
- `gts snapshot <NODE-ID> --file <PATH> --summary <TEXT>`
- `gts federate <NODE-ID> --bundle <PATH> --public-key <SPKI.pem>`
- `gts review <NODE-ID> [--verdict <pass|fail>] --report <PATH> [--attestation <REVIEW.json>]`

## Diagnostics, Approval, Delivery & Bundles

- `gts status`
- `gts check`
- `gts delivery-check`
- `gts report [--proof]`
- `gts next`
- `gts doctor`
- `gts approve <GATE-ID> --approved-by <NAME>`
- `gts deliver`
- `gts reopen --reason <TEXT>`
- `gts export --output <PATH> [--compress]`
- `gts sign-bundle <BUNDLE> --signing-key <PKCS8.pem>`
- `gts verify-bundle <BUNDLE> [--public-key <SPKI.pem>]`
- `gts sign-file <FILE> --signing-key <PKCS8.pem> [--signature <OUT>]`
- `gts verify-file <FILE> --public-key <SPKI.pem> [--signature <SIG>]`
- `gts artifact plan [--bundle <PATH>] [--public-key <SPKI.pem>]`
- `gts artifact prune [--bundle <PATH>] [--public-key <SPKI.pem>] [--apply] [--reason <TEXT>]`

## Worker, Lease & Authority

- `gts worker enroll --principal <NAME> --worker-key <SPKI.pem> --out <grant.json>`
- `gts worker revoke --grant <grant.json> --reason <TEXT>`
- `gts workers`
- `gts lease issue`, `gts lease rotate`, `gts lease revoke`
- `gts authority create --authority-root <DIR> --name <NAME> --kind <KIND>`
- `gts authority list --authority-root <DIR>`
- `gts journal --dir <JOURNAL-DIR>`
- `gts audit --output <PATH>`

## Checkpoints, Audit & Plugin Host

- `gts checkpoint create --output <PATH>`
- `gts checkpoint verify <PATH>`
- `gts checkpoint witness <PATH> --key <PKCS8.pem> --principal <NAME> --output <PATH>`
- `gts audit --output <PATH>`
- `gts plugin-host`

## Lifecycle & Sessions

- `gts session cancel <SESSION-ID> --reason <TEXT>`
- `gts session timeout <SESSION-ID> --reason <TEXT>`
- `gts escalate <NODE-ID> --reason <TEXT> --impact <TEXT> --options <CSV>`
- `gts escalation resolve <ESC-ID> --decision <TEXT>`
- `gts plan revise --reason <TEXT> --summary <TEXT>`
- `gts cycle close --reason <TEXT>`
- `gts cycle renew --name <NAME> --kind <code|docs|research|operation> --profile <light|standard|strict>`
