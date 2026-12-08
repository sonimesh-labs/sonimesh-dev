#!/usr/bin/env python3
"""Keep repository checkers and build gates wired into public CI.

The workflow is the command reference. Local development notes are not required
in a fresh checkout and are not a second copy of the CI command inventory.
Hardware-bound tools run their self-tests without requiring connected devices.
"""

from __future__ import annotations

import re
import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
CI_PATH = REPO_ROOT / ".github" / "workflows" / "ci.yml"

SELF_TEST_ONLY = frozenset(
    {
        "android_capture_preflight.py",
        "android_discovery_preflight.py",
        "check_android_capture_record.py",
        "check_android_discovery_record.py",
        "check_output_lifecycle_log.py",
        "check_output_recovery_log.py",
        "check_output_soak_log.py",
    }
)

BUILD_COMMANDS = (
    "cargo fmt --all -- --check",
    "cargo clippy --workspace --all-targets --all-features -- -D warnings",
    "cargo test --workspace --all-targets --all-features",
    "cargo run -p sonimesh-network-simulator",
    "npm test",
    "npm run build",
)
GRADLE_TASKS = (
    "lintDebug",
    "testDebugUnitTest",
    "assembleDebug",
    ":pairing-protocol:lint",
    ":pairing-protocol:assemble",
    ":pairing-client:lint",
    ":pairing-client:testDebugUnitTest",
    ":discovery-spike:lintDebug",
    ":discovery-spike:assembleDebugAndroidTest",
    ":tls-provider-spike:assembleDebugAndroidTest",
)


def discover_tools() -> list[str]:
    """Returns standalone public Python checkers; local tools stay outside CI."""
    return sorted(path.name for path in (REPO_ROOT / "tools").glob("*.py"))


def ci_wiring_errors(ci_text: str) -> list[str]:
    """Returns missing checker modes, stale references, and missing build gates."""
    ci_text = ci_text.replace("\r", "")
    tools = frozenset(discover_tools())
    referenced = set(re.findall(r"python\s+tools/([\w.]+)", ci_text))
    errors: list[str] = []
    stale = sorted(referenced - tools)
    if stale:
        errors.append("CI references tools that do not exist: " + ", ".join(stale))
    for name in sorted(tools):
        if not re.search(rf"python\s+tools/{re.escape(name)}\s+--self-test", ci_text):
            errors.append(f"CI does not run {name} --self-test")
        if name not in SELF_TEST_ONLY and not re.search(
            rf"python\s+tools/{re.escape(name)}\s*$", ci_text, re.MULTILINE
        ):
            errors.append(f"CI does not run {name} in normal mode")

    for command in BUILD_COMMANDS:
        if command not in ci_text:
            errors.append(f"CI is missing build command: {command}")
    gradle_tasks = {
        token
        for line in ci_text.splitlines()
        if "gradlew" in line and not line.lstrip().startswith("#")
        for token in line.split()
    }
    for task in GRADLE_TASKS:
        if task not in gradle_tasks:
            errors.append(f"CI is missing Gradle task: {task}")
    return errors


def main() -> int:
    try:
        ci_text = CI_PATH.read_text(encoding="utf-8")
    except OSError as error:
        print(f"cannot read CI workflow: {error}", file=sys.stderr)
        return 2
    errors = ci_wiring_errors(ci_text)
    for error in errors:
        print(error, file=sys.stderr)
    if errors:
        print(f"CI wiring: {len(errors)} error(s)", file=sys.stderr)
        return 1
    print("CI wiring: ok")
    return 0


def wired_ci_text() -> str:
    """Builds a fixture containing every checker mode and build gate."""
    lines = ["run: |"]
    for name in discover_tools():
        lines.append(f"  python tools/{name} --self-test")
        if name not in SELF_TEST_ONLY:
            lines.append(f"  python tools/{name}")
    lines.extend(f"run: {command}" for command in BUILD_COMMANDS)
    lines.append("run: ./gradlew " + " ".join(GRADLE_TASKS) + " --no-daemon")
    return "\n".join(lines) + "\n"


class CiWiringTests(unittest.TestCase):
    def test_accepts_a_fully_wired_ci_step(self) -> None:
        self.assertEqual(ci_wiring_errors(wired_ci_text()), [])

    def test_reports_a_missing_tool(self) -> None:
        missing = discover_tools()[0]
        text = wired_ci_text().replace(f"python tools/{missing} --self-test", "")
        self.assertIn(f"CI does not run {missing} --self-test", ci_wiring_errors(text))

    def test_reports_a_missing_normal_mode(self) -> None:
        name = next(name for name in discover_tools() if name not in SELF_TEST_ONLY)
        text = wired_ci_text().replace(f"  python tools/{name}\n", "")
        self.assertIn(f"CI does not run {name} in normal mode", ci_wiring_errors(text))

    def test_reports_a_stale_ci_reference(self) -> None:
        text = wired_ci_text() + "  python tools/check_removed.py --self-test\n"
        self.assertIn(
            "CI references tools that do not exist: check_removed.py",
            ci_wiring_errors(text),
        )

    def test_hardware_bound_tools_still_require_self_tests(self) -> None:
        for name in SELF_TEST_ONLY:
            with self.subTest(name=name):
                text = wired_ci_text().replace(f"  python tools/{name} --self-test\n", "")
                self.assertIn(f"CI does not run {name} --self-test", ci_wiring_errors(text))

    def test_reports_each_missing_build_command(self) -> None:
        for command in BUILD_COMMANDS:
            with self.subTest(command=command):
                text = wired_ci_text().replace(f"run: {command}\n", "")
                self.assertIn(f"CI is missing build command: {command}", ci_wiring_errors(text))

    def test_reports_each_missing_gradle_task(self) -> None:
        for task in GRADLE_TASKS:
            with self.subTest(task=task):
                text = wired_ci_text().replace(f" {task} ", " ")
                self.assertIn(f"CI is missing Gradle task: {task}", ci_wiring_errors(text))

    def test_gradle_task_in_comment_does_not_satisfy_gate(self) -> None:
        text = wired_ci_text().replace(" testDebugUnitTest ", " ")
        text += "# ./gradlew testDebugUnitTest\n"
        self.assertIn("CI is missing Gradle task: testDebugUnitTest", ci_wiring_errors(text))


if __name__ == "__main__":
    if "--self-test" in sys.argv:
        sys.argv.remove("--self-test")
        unittest.main()
    else:
        raise SystemExit(main())
