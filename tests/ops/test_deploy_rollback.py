"""Verify deploy_from_r2.sh automatic rollback and deploy.yml CI/CD hardening contracts."""
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
DEPLOY_SCRIPT = ROOT / "scripts/deploy/deploy_from_r2.sh"
DEPLOY_WORKFLOW = ROOT / ".github/workflows/deploy.yml"
AGENT_LOCK = ROOT / "deploy/docker/agent.lock.json"


class DeployWorkflowHardeningTests(unittest.TestCase):
    def test_deploy_workflow_enforces_ssh_known_hosts_timeouts_and_ssot_agent_pin(self):
        text = DEPLOY_WORKFLOW.read_text(encoding="utf-8")
        # SSH must never disable host key checking
        self.assertNotIn("StrictHostKeyChecking=no", text)
        self.assertNotIn("UserKnownHostsFile=/dev/null", text)
        self.assertIn("StrictHostKeyChecking=yes", text)
        self.assertIn("SSH_KNOWN_HOSTS", text)

        # Unused paths-filter must not run in check-changes
        self.assertNotIn("dorny/paths-filter", text)

        # Cross-repo E2E must consume single-source agent.lock.json revision
        lock = json.loads(AGENT_LOCK.read_text(encoding="utf-8"))
        self.assertRegex(lock["revision"], r"^[0-9a-f]{40}$")
        self.assertIn("needs.check-changes.outputs.agent_revision", text)
        self.assertIn("deploy/docker/agent.lock.json", text)

        # Every top-level job must declare timeout-minutes
        jobs_block = text.split("\njobs:\n", 1)[1]
        job_headers = list(re.finditer(r"^  ([a-z0-9-]+):\n", jobs_block, re.MULTILINE))
        self.assertGreaterEqual(len(job_headers), 6)
        for idx, match in enumerate(job_headers):
            name = match.group(1)
            start = match.end()
            end = job_headers[idx + 1].start() if idx + 1 < len(job_headers) else len(jobs_block)
            body = jobs_block[start:end]
            self.assertRegex(
                body,
                re.compile(r"^    timeout-minutes:\s*\d+", re.MULTILINE),
                f"Job {name!r} in deploy.yml must declare timeout-minutes",
            )


class DeployRollbackTests(unittest.TestCase):
    def test_rollback_helper_restores_previous_binary_index_sha_and_logs_event(self):
        script_src = DEPLOY_SCRIPT.read_text(encoding="utf-8")
        self.assertIn("rollback_release()", script_src)
        self.assertIn("saudade_blog_bin.prev", script_src)
        self.assertIn("business_smoke_ok", script_src)

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "logs").mkdir()
            (root / "frontend/dist").mkdir(parents=True)
            (root / "target/release").mkdir(parents=True)

            prev_sha = "1" * 40
            bad_sha = "2" * 40
            (root / "logs/.prev_index.html").write_text("<!-- prev --><div id=\"root\"></div>", encoding="utf-8")
            (root / "logs/.prev_build_info.json").write_text(f'{{"sha":"{prev_sha}"}}\n', encoding="utf-8")
            (root / "frontend/dist/index.html").write_text("<!-- broken -->", encoding="utf-8")
            (root / "frontend/dist/build-info.json").write_text(f'{{"sha":"{bad_sha}"}}\n', encoding="utf-8")
            (root / "logs/.last_deploy_sha").write_text(bad_sha, encoding="utf-8")

            (root / "target/release/saudade_blog_bin.prev").write_bytes(b"PREV-ELF-BINARY")
            (root / "target/release/saudade_blog_bin").write_bytes(b"BAD-ELF-BINARY")

            # Extract the helper functions cleanly and invoke rollback_release in isolation.
            harness = f"""
set -euo pipefail
cd "{root}"
PREV_SHA="{prev_sha}"
SHA="{bad_sha}"
HAD_PREV_INDEX=1
HAD_PREV_BUILD_INFO=1
HAD_PREV_BIN=1
BIN_REPLACED=1
SAUDADE_READY_WAIT_SECS=1
SAUDADE_RESTART_CMD='echo restarted >> "{root}/logs/restart_calls.txt"'
backend_ready() {{ return 0; }}
eval "$(awk '/^restart_backend_service\\(\\)/,/^echo "===/' "{DEPLOY_SCRIPT}" | sed '$d')"
rollback_release "business_smoke_failed"
"""
            res = subprocess.run(["bash", "-c", harness], capture_output=True, text=True, timeout=10)
            self.assertEqual(res.returncode, 0, res.stderr + res.stdout)
            self.assertEqual((root / "target/release/saudade_blog_bin").read_bytes(), b"PREV-ELF-BINARY")
            self.assertIn("<!-- prev -->", (root / "frontend/dist/index.html").read_text(encoding="utf-8"))
            self.assertIn(prev_sha, (root / "frontend/dist/build-info.json").read_text(encoding="utf-8"))
            self.assertEqual((root / "logs/.last_deploy_sha").read_text(encoding="utf-8").strip(), prev_sha)
            self.assertTrue((root / "logs/restart_calls.txt").exists())
            rb_log = (root / "logs/rollback.log").read_text(encoding="utf-8")
            self.assertIn(f"failed_sha={bad_sha}", rb_log)
            self.assertIn(f"restored_sha={prev_sha}", rb_log)
            self.assertIn("status=restored_and_ready", rb_log)
            self.assertIn("reason=business_smoke_failed", rb_log)


if __name__ == "__main__":
    unittest.main()
