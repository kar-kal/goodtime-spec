# gts CLI Command Reference

All mutating commands require `--actor <meta|object|review|operator> --actor-session <id>`
(and optionally `--capability <token>` or global `--root <dir> --json --operation-id <id>`).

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
- `gts migrate [--dry-run] [--backup]`

## Worktree Isolation (`meta` / `operator`)

- `gts worktree allocate <NODE-ID> --session <SESSION-ID>`
- `gts worktree sync <NODE-ID> --session <SESSION-ID>`
- `gts worktree reconcile <NODE-ID> --session <SESSION-ID> [--strategy <manual|ours|theirs>]`

## Production & Effect Proxy (`object` / `meta` / `operator`)

- `gts start <NODE-ID>` (`object`)
- `gts produce <NODE-ID>` (`object`)
- `gts retry <NODE-ID>` (`object`)
- `gts block <NODE-ID> --reason <TEXT>`
- `gts effect prepare <NODE-ID> --argv <JSON_ARRAY> --rollback <HINT> [--timeout <SECONDS>]` (`object` / `meta` / `operator`)
- `gts effect execute <EFF-ID> --digest <SHA256> --gate <GATE-ID>` (`operator` / `meta`)

## Assurance, Evidence & Review (`review` / `meta` / `operator`)

- `gts red <TEST-ID>`
- `gts observe <TEST-ID>`
- `gts semantic run --argv <JSON_ARRAY> --report <PATH> [--timeout <SECS>]`
- `gts semantic record --report <PATH>`
- `gts semantic review <PROVIDER> --mutant <ID> --as <accepted|equivalent|test_gap|unknown> --reason <TEXT> --reviewed-by <NAME>` (`review`)
- `gts semantic exempt --frs <FR-IDS> --reason <TEXT> --owner <NAME>`
- `gts snapshot <NODE-ID> --file <PATH> --summary <TEXT>`
- `gts federate <NODE-ID> --bundle <PATH> --public-key <SPKI.pem>`
- `gts review <NODE-ID> [--verdict <pass|fail>] --report <PATH>` (`review`)

## Diagnostics, Approval, Delivery & Bundles

- `gts status`
- `gts check`
- `gts report [--proof]`
- `gts next`
- `gts doctor`
- `gts approve <GATE-ID> --approved-by <NAME>` (`operator` / `meta`)
- `gts deliver` (`operator` / `meta`)
- `gts reopen --reason <TEXT>` (`meta` / `operator`)
- `gts export --output <PATH> [--compress]`
- `gts sign-bundle <BUNDLE> --signing-key <PKCS8.pem>`
- `gts verify-bundle <BUNDLE> [--public-key <SPKI.pem>]`
- `gts sign-file <FILE> --signing-key <PKCS8.pem> [--signature <OUT>]`
- `gts verify-file <FILE> --public-key <SPKI.pem> [--signature <SIG>]`
- `gts artifact plan [--bundle <PATH>] [--public-key <SPKI.pem>]`
- `gts artifact prune [--bundle <PATH>] [--public-key <SPKI.pem>] [--apply] [--reason <TEXT>]`

## Lifecycle & Sessions

- `gts session cancel <SESSION-ID> --reason <TEXT>`
- `gts session timeout <SESSION-ID> --reason <TEXT>`
- `gts escalate <NODE-ID> --reason <TEXT> --impact <TEXT> --options <CSV>`
- `gts escalation resolve <ESC-ID> --decision <TEXT>`
- `gts plan revise --reason <TEXT> --summary <TEXT>`
- `gts cycle close --reason <TEXT>`
- `gts cycle renew --name <NAME> --kind <code|docs|research|operation> --profile <light|standard|strict>`
