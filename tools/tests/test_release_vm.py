from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "tools" / "linux_vm_powerloss.sh"


class LinuxVmPowerLossTests(unittest.TestCase):
    def test_script_kills_the_guest_without_unmounting(self):
        text = SCRIPT.read_text()
        self.assertIn("losetup /dev/loop0", text)
        self.assertIn("mount /dev/loop0 /mnt/gts", text)
        self.assertIn("GTS_CRASH_POINT=after-journal", text)
        self.assertIn("container kill", text)
        self.assertNotIn("umount /mnt/gts", text)

    def test_image_contains_the_linux_helpers(self):
        text = SCRIPT.read_text()
        self.assertIn("container cp", text)
        self.assertIn("gts-store-crash-helper", text)
        self.assertIn("gts-store-verify", text)
        self.assertIn("container commit", text)

    def test_verification_accepts_only_original_or_committed(self):
        text = SCRIPT.read_text()
        self.assertIn("GTS_EXPECT_EITHER=1", text)
        self.assertIn("GTS_ORIGINAL_NAME=initial", text)
        self.assertIn("GTS_COMMITTED_NAME=committed-after-vm-loss", text)
        self.assertIn("gts-store-verify /mnt/gts/root", text)

    def test_skips_without_the_apple_container_runtime(self):
        text = SCRIPT.read_text()
        self.assertIn("command -v container", text)
        self.assertIn("container system status", text)
        self.assertIn("skipped", text)
        self.assertIn("mkfs.ext4", text)


if __name__ == "__main__":
    unittest.main()
