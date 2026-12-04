# ADR-0105: Linux guest VM power-loss evidence

- Status: superseded by ADR-0121
- Date: 2026-12-02
- Validation: PASS

## Context

ADR-0104 exercised an APFS disk image detach/reattach, which proves recovery
from a block-device interruption but not from a guest VM crash. Gate 17 calls
for VM/block-layer power-loss evidence. The local host is macOS and has no
Linux root, device-mapper, or hypervisor beyond Apple's native `container`
runtime, which runs each container in a lightweight Linux VM.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Apple container Linux guest with an ext4 loop image, killed without unmount | Real Linux ext4 block layer inside a VM; VM terminates with dirty cache | Not a physical host power cut; no device-mapper | Chosen |
| APFS image detach/reattach | Available everywhere | Does not terminate a guest VM | Kept as a second check |
| Linux VM with dm-flakey | Stronger write-drop control | Kernel lacks device-mapper; needs a privileged Linux host | Deferred |
| Physical power-cut lab | Strongest evidence | Hardware and remote hands | Deferred |

## Decision

1. Add `tools/linux_vm_powerloss.sh` for Apple's native `container` runtime.
2. Build `gts-store-crash-helper` and `gts-store-verify` for
   `aarch64-unknown-linux-musl` with `rust-lld` and stage them into a Linux
   image with `container cp` and `container commit`.
3. Format a 64 MiB ext4 image on the host with `mkfs.ext4` from Homebrew
   e2fsprogs, then loop-mount it inside the guest VM.
4. Run the crash helper with `GTS_CRASH_POINT=after-journal` and require exit
   code 99.
5. Kill the guest VM without unmounting, so the guest page cache is lost.
6. Start a fresh VM, loop-mount the same image, and require either the
   original state with zero events or the committed state with one event, with
   no journal residue.
7. Skip cleanly when the container runtime, rust target, or `mkfs.ext4` is
   unavailable.

## Assumptions

- A1: The ext4 image is persisted through the host bind mount; guest writes
  that reached the host survive, unflushed guest writes do not.
- A2: Killing the VM does not run a guest sync or unmount.
- A3: ext4 journal replay either restores the original state or completes the
  committed state.

## Consequences

- Positive: A real Linux ext4 block layer and a terminated Linux VM are
  exercised, not only a filesystem image detach.
- Positive: The check runs locally on macOS with no Docker daemon.
- Positive: Mixed state and journal residue fail the check.
- Negative: No device-mapper or write-drop control.
- Negative: This is a guest VM power loss, not a physical host power cut.
- Negative: The host page cache and virtiofs backing store remain in the path.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Guest VM kill after the journal leaves a recoverable store | `tools/linux_vm_powerloss.sh` | `name=initial events=0 journal=false` then `linux vm powerloss: ok` | PASS |
| V-2 | Only original or committed state is accepted | `gts-store-verify` either-state mode | same run | PASS |
| V-3 | The script skips without the required runtime | Script inspection | `test_release_vm` | PASS |
| V-4 | The workspace still passes | Full verification | `./tools/verify.sh` | PASS |

## Revisit triggers

- dm-flakey or a privileged Linux fault host.
- Physical host power-cut lab.
- ext4 feature or mount-option changes.
- Additional filesystems or Windows runtime evidence.

## Rollback

Remove the script and its test. The APFS image check and store formats are
unchanged.
