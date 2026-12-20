#!/usr/bin/env python3
"""Keep repository checkers and build gates wired into public CI.

The workflow is the command reference. Local development notes are not required
in a fresh checkout and are not a second copy of the CI command inventory.
Hardware-bound tools run their self-tests without requiring connected devices.
"""

from __future__ import annotations

import shlex
import sys
import unittest
from pathlib import Path

import yaml

REPO_ROOT = Path(__file__).resolve().parent.parent
CI_PATH = REPO_ROOT / ".github" / "workflows" / "validate.yml"
BUILD_PATH = REPO_ROOT / ".github" / "workflows" / "build.yml"
PACKAGE_PATH = REPO_ROOT / ".github" / "workflows" / "package.yml"
RELEASE_PATH = REPO_ROOT / ".github" / "workflows" / "release.yml"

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
    "cargo clippy --locked --workspace --all-targets --all-features -- -D warnings",
    "cargo test --locked --workspace --all-targets --all-features",
    "cargo run --locked -p sonimesh-network-simulator",
    "cargo +1.88.0 fmt --manifest-path apps/desktop-ui/src-tauri/Cargo.toml --all -- --check",
    "cargo +1.88.0 fmt --manifest-path tools/paired-lab-control/Cargo.toml --all -- --check",
    "cargo +1.88.0 clippy --manifest-path apps/desktop-ui/src-tauri/Cargo.toml --locked --all-targets -- -D warnings",
    "cargo +1.88.0 test --manifest-path apps/desktop-ui/src-tauri/Cargo.toml --locked --all-targets",
    "cargo +1.88.0 clippy --manifest-path tools/paired-lab-control/Cargo.toml --locked --all-targets --all-features -- -D warnings",
    "cargo +1.88.0 test --manifest-path tools/paired-lab-control/Cargo.toml --locked --all-targets --all-features",
    "./tools/build-windows-lab.ps1",
    "python tools/build-desktop-lab.py",
    "python tools/build-desktop-lab.py --bundle",
    "python tools/package-desktop-lab.py --output dist-artifacts",
    "python tools/verify-desktop-distribution.py --self-test",
    "./tools/test-controlled-lab.ps1 -SelfTest",
    "npm test",
    "npm run build",
)
GRADLE_TASKS = (
    "lintDebug",
    "testDebugUnitTest",
    "assembleDebug",
    ":app:assembleDebugAndroidTest",
    ":opus-spike:assembleDebugAndroidTest",
    ":pairing-protocol:lint",
    ":pairing-protocol:assemble",
    ":pairing-client:lint",
    ":pairing-client:testDebugUnitTest",
    ":discovery-spike:lintDebug",
    ":discovery-spike:assembleDebugAndroidTest",
    ":tls-provider-spike:assembleDebugAndroidTest",
)
VALIDATION_WORKFLOW = "./.github/workflows/validate.yml"
PACKAGE_WORKFLOW = "./.github/workflows/package.yml"
RELEASE_WORKFLOW = "./.github/workflows/release.yml"
VALIDATION_NAME = "Validation CI"
BUILD_NAME = "Build CI"
PACKAGE_NAME = "Package CI"
RELEASE_NAME = "Release CI"
INCLUDE_MACOS_VALUE = "${{ inputs.include_macos }}"
VALIDATION_CONCURRENCY_GROUP = (
    "sonimesh-validation-${{ github.event.pull_request.number || github.ref }}"
)
BUILD_CONCURRENCY_GROUP = "sonimesh-build-${{ github.ref }}"
RELEASE_CONCURRENCY_GROUP = "sonimesh-release-${{ github.ref }}"
RELEASE_VERSION_ENV = "${{ github.ref_type == 'tag' && github.ref_name || '' }}"


def discover_tools() -> list[str]:
    """Returns standalone public Python checkers; local tools stay outside CI."""
    return sorted(path.name for path in (REPO_ROOT / "tools").glob("*.py")
                  if path.name.startswith("check_") or path.name.endswith("_preflight.py"))


class WorkflowLoader(yaml.BaseLoader):
    """Read Actions scalars as strings, retaining the YAML key 'on'."""

    def construct_mapping(self, node: yaml.MappingNode, deep: bool = False) -> dict:
        mapping: dict = {}
        for key_node, value_node in node.value:
            key = self.construct_object(key_node, deep=deep)
            if not isinstance(key, str) or key in mapping:
                raise ValueError(f"duplicate or invalid workflow key: {key!r}")
            mapping[key] = self.construct_object(value_node, deep=deep)
        return mapping


def required_step(value: dict) -> bool:
    """Exclude explicitly disabled or non-blocking jobs and steps."""
    condition = "".join(str(value.get("if", "")).split()).lower()
    return condition not in {"false", "${{false}}"} and str(
        value.get("continue-on-error", "false")
    ).lower() == "false"


def workflow_commands(ci_text: str, job_id: str | None = None) -> list[list[str]]:
    """Read direct commands from required run steps, not names or comments.

    This is a wiring check for the repository's explicit command steps, not a
    shell interpreter or a replacement for a workflow syntax validator.
    """
    workflow = yaml.load(ci_text, Loader=WorkflowLoader)
    if not isinstance(workflow, dict) or not isinstance(workflow.get("jobs"), dict):
        raise ValueError("workflow must contain a jobs mapping")
    commands: list[list[str]] = []
    for name, job in workflow["jobs"].items():
        if job_id is not None and name != job_id:
            continue
        if not isinstance(job, dict):
            raise ValueError("workflow job must be a mapping")
        if not required_step(job):
            continue
        for step in job.get("steps", []):
            if not isinstance(step, dict):
                raise ValueError("workflow step must be a mapping")
            if not required_step(step):
                continue
            for line in step.get("run", "").splitlines():
                tokens = shlex.split(line, comments=True)
                if tokens:
                    commands.append(tokens)
    return commands


def requested_gradle_tasks(command: list[str]) -> set[str]:
    """Only count tasks that this Gradle invocation will actually execute."""
    if command[0] not in {"./gradlew", "./gradlew.bat"} or any(
        option in command for option in ("--dry-run", "-m", "--help", "-h", "--tasks", "--version", "-v")
    ):
        return set()
    requested: set[str] = set()
    excluded: set[str] = set()
    arguments = iter(command[1:])
    for argument in arguments:
        if argument in {"-x", "--exclude-task"}:
            excluded.add(next(arguments, ""))
        elif argument.startswith("--exclude-task="):
            excluded.add(argument.split("=", 1)[1])
        elif not argument.startswith("-"):
            requested.add(argument)
    return {task for task in requested if task not in excluded and task.rsplit(":", 1)[-1] not in excluded}


def boolean_input_errors(
    workflow: dict, trigger: str, input_name: str, label: str, expected_default: bool = True
) -> list[str]:
    """Require an explicitly typed and defaulted boolean workflow input."""
    triggers = workflow.get("on")
    trigger_definition = triggers.get(trigger) if isinstance(triggers, dict) else None
    inputs = trigger_definition.get("inputs") if isinstance(trigger_definition, dict) else None
    definition = inputs.get(input_name) if isinstance(inputs, dict) else None
    label = f"{label} {trigger} input {input_name}"
    if not isinstance(definition, dict) or str(definition.get("type", "")).lower() != "boolean":
        return [f"{label} must be boolean"]
    if str(definition.get("default", "")).lower() != str(expected_default).lower():
        return [f"{label} must default to {str(expected_default).lower()}"]
    return []


def matrix_references_input(workflow: dict, job_id: str, input_expression: str) -> bool:
    """Return whether a job's matrix depends on the named workflow input."""
    jobs = workflow.get("jobs")
    job = jobs.get(job_id) if isinstance(jobs, dict) else None
    strategy = job.get("strategy") if isinstance(job, dict) else None
    matrix = strategy.get("matrix") if isinstance(strategy, dict) else None
    return input_expression in yaml.safe_dump(matrix)


def ci_trigger_errors(workflow: dict) -> list[str]:
    """Keep routine CI limited to merge validation rather than packaging."""
    triggers = workflow.get("on")
    if not isinstance(triggers, dict):
        return ["CI must declare push, pull_request, workflow_dispatch, and workflow_call triggers"]

    errors: list[str] = []
    push = triggers.get("push")
    branches = push.get("branches") if isinstance(push, dict) else None
    if branches != ["main"]:
        errors.append("CI push trigger must be limited to main")
    for trigger in ("pull_request", "workflow_dispatch", "workflow_call"):
        if trigger not in triggers:
            errors.append(f"CI must declare the {trigger} trigger")

    workflow_call = triggers.get("workflow_call")
    inputs = workflow_call.get("inputs") if isinstance(workflow_call, dict) else None
    publish = inputs.get("publish_artifacts") if isinstance(inputs, dict) else None
    if not isinstance(publish, dict) or str(publish.get("type", "")).lower() != "boolean":
        errors.append("CI workflow_call input publish_artifacts must be boolean")
    elif str(publish.get("default", "")).lower() != "false":
        errors.append("CI must not publish artifacts by default")
    errors.extend(
        boolean_input_errors(
            workflow, "workflow_dispatch", "include_macos", "Validation CI"
        )
    )
    errors.extend(
        boolean_input_errors(
            workflow, "workflow_call", "include_macos", "Validation CI"
        )
    )
    return errors


def workflow_concurrency_errors(
    workflow: dict, expected_name: str, expected_group: str, label: str
) -> list[str]:
    """Require stable names and responsibility-scoped self-cancellation groups."""
    errors: list[str] = []
    if workflow.get("name") != expected_name:
        errors.append(f"{label} must be named {expected_name}")

    concurrency = workflow.get("concurrency")
    if not isinstance(concurrency, dict):
        errors.append(f"{label} must declare workflow concurrency")
    else:
        if concurrency.get("group") != expected_group:
            errors.append(f"{label} concurrency group must be {expected_group}")
        if str(concurrency.get("cancel-in-progress", "")).lower() != "true":
            errors.append(f"{label} must cancel superseded runs")
    return errors


def ci_wiring_errors(ci_text: str) -> list[str]:
    """Returns missing checker modes, stale references, and missing build gates."""
    try:
        commands = workflow_commands(ci_text)
    except (yaml.YAMLError, ValueError, TypeError, AttributeError) as error:
        return [f"cannot inspect CI workflow: {error}"]
    tools = frozenset(discover_tools())
    referenced = {
        command[1].removeprefix("tools/")
        for command in commands
        if len(command) >= 2 and command[0] == "python" and command[1].startswith("tools/")
    }
    errors: list[str] = []
    existing = {path.name for path in (REPO_ROOT / "tools").glob("*.py")}
    stale = sorted(referenced - existing)
    if stale:
        errors.append("CI references tools that do not exist: " + ", ".join(stale))
    for name in sorted(tools):
        if ["python", f"tools/{name}", "--self-test"] not in commands:
            errors.append(f"CI does not run {name} --self-test")
        if name not in SELF_TEST_ONLY and ["python", f"tools/{name}"] not in commands:
            errors.append(f"CI does not run {name} in normal mode")

    for command in BUILD_COMMANDS:
        required = shlex.split(command)
        candidates = workflow_commands(ci_text, "desktop-ui") if required[0] == "npm" else commands
        if not any(
            tokens == required if required[0] in {"cargo", "python"} else tokens[:len(required)] == required
            for tokens in candidates
        ):
            errors.append(f"CI is missing build command: {command}")
    gradle_tasks = {
        token
        for command in commands
        for token in requested_gradle_tasks(command)
    }
    for task in GRADLE_TASKS:
        if task not in gradle_tasks:
            errors.append(f"CI is missing Gradle task: {task}")
    workflow = yaml.load(ci_text, Loader=WorkflowLoader)
    env = workflow.get("env")
    if not isinstance(env, dict) or env.get("SONIMESH_BUILD_VERSION") != RELEASE_VERSION_ENV:
        errors.append("Validation CI must export the tagged build version")
    errors.extend(ci_trigger_errors(workflow))
    errors.extend(
        workflow_concurrency_errors(
            workflow, VALIDATION_NAME, VALIDATION_CONCURRENCY_GROUP, "Validation CI"
        )
    )
    if not matrix_references_input(workflow, "desktop-unix", "inputs.include_macos"):
        errors.append("Validation CI desktop matrix must gate macOS with include_macos")
    return errors


def build_wiring_errors(build_text: str) -> list[str]:
    """Require manual packaging to reuse validation before it assembles outputs."""
    try:
        workflow = yaml.load(build_text, Loader=WorkflowLoader)
    except (yaml.YAMLError, ValueError, TypeError, AttributeError) as error:
        return [f"cannot inspect build workflow: {error}"]
    if not isinstance(workflow, dict) or not isinstance(workflow.get("jobs"), dict):
        return ["build workflow must contain a jobs mapping"]

    errors: list[str] = []
    errors.extend(
        workflow_concurrency_errors(
            workflow, BUILD_NAME, BUILD_CONCURRENCY_GROUP, "Build CI"
        )
    )
    errors.extend(
        boolean_input_errors(
            workflow, "workflow_dispatch", "include_macos", "Build CI"
        )
    )
    triggers = workflow.get("on")
    if not isinstance(triggers, dict) or set(triggers) != {"workflow_dispatch"}:
        errors.append("Build workflow must be manual-only")

    jobs = workflow["jobs"]
    validation = jobs.get("validation")
    if not isinstance(validation, dict) or not required_step(validation):
        errors.append("Build workflow must run a required validation job")
    else:
        if validation.get("uses") != VALIDATION_WORKFLOW:
            errors.append("Build validation must reuse the Validation CI workflow")
        inputs = validation.get("with")
        publish = inputs.get("publish_artifacts") if isinstance(inputs, dict) else None
        if str(publish).lower() != "true":
            errors.append("Build validation must publish artifacts")
        include_macos = inputs.get("include_macos") if isinstance(inputs, dict) else None
        if include_macos != INCLUDE_MACOS_VALUE:
            errors.append("Build validation must forward include_macos")

    package = jobs.get("package")
    if not isinstance(package, dict) or not required_step(package):
        errors.append("Build workflow must run a required package job")
    else:
        needs = package.get("needs", [])
        needs = [needs] if isinstance(needs, str) else needs
        if not isinstance(needs, list) or "validation" not in needs:
            errors.append("Build packaging must depend on validation")
        if package.get("uses") != PACKAGE_WORKFLOW:
            errors.append("Build workflow must call the reusable package workflow")
        if "if" in package:
            errors.append("Build packaging must not bypass validation with a condition")
        inputs = package.get("with")
        include_macos = inputs.get("include_macos") if isinstance(inputs, dict) else None
        if include_macos != INCLUDE_MACOS_VALUE:
            errors.append("Build packaging must forward include_macos")
    return errors


def package_wiring_errors(package_text: str) -> list[str]:
    """Keep optional macOS publication behind one explicit reusable input."""
    try:
        workflow = yaml.load(package_text, Loader=WorkflowLoader)
    except (yaml.YAMLError, ValueError, TypeError, AttributeError) as error:
        return [f"cannot inspect package workflow: {error}"]
    if not isinstance(workflow, dict) or not isinstance(workflow.get("jobs"), dict):
        return ["package workflow must contain a jobs mapping"]

    errors: list[str] = []
    if workflow.get("name") != PACKAGE_NAME:
        errors.append(f"Package workflow must be named {PACKAGE_NAME}")
    env = workflow.get("env")
    if not isinstance(env, dict) or env.get("SONIMESH_BUILD_VERSION") != RELEASE_VERSION_ENV:
        errors.append("Package CI must export the tagged build version")
    triggers = workflow.get("on")
    if not isinstance(triggers, dict) or set(triggers) != {"workflow_call"}:
        errors.append("Package workflow must remain reusable-only")
    errors.extend(
        boolean_input_errors(
            workflow, "workflow_call", "include_macos", "Package CI"
        )
    )
    for job_id in ("desktop", "publish"):
        if not matrix_references_input(workflow, job_id, "inputs.include_macos"):
            errors.append(f"Package CI {job_id} matrix must gate macOS with include_macos")
    return errors


def release_wiring_errors(release_text: str) -> list[str]:
    """Require tag pushes to pass validation and packaging before publication."""
    try:
        workflow = yaml.load(release_text, Loader=WorkflowLoader)
    except (yaml.YAMLError, ValueError, TypeError, AttributeError) as error:
        return [f"cannot inspect release workflow: {error}"]
    if not isinstance(workflow, dict) or not isinstance(workflow.get("jobs"), dict):
        return ["release workflow must contain a jobs mapping"]

    errors: list[str] = []
    errors.extend(
        workflow_concurrency_errors(
            workflow, RELEASE_NAME, RELEASE_CONCURRENCY_GROUP, "Release CI"
        )
    )
    triggers = workflow.get("on")
    push = triggers.get("push") if isinstance(triggers, dict) else None
    tags = push.get("tags") if isinstance(push, dict) else None
    if not isinstance(triggers, dict) or set(triggers) != {"push"} or tags != ["*"]:
        errors.append("Release workflow must run only on pushed tags")

    jobs = workflow["jobs"]
    validation = jobs.get("validation")
    if not isinstance(validation, dict) or not required_step(validation):
        errors.append("Release workflow must run a required validation job")
    else:
        if validation.get("uses") != VALIDATION_WORKFLOW:
            errors.append("Release validation must reuse the Validation CI workflow")
        inputs = validation.get("with")
        publish = inputs.get("publish_artifacts") if isinstance(inputs, dict) else None
        if str(publish).lower() != "true":
            errors.append("Release validation must publish artifacts")
        include_macos = inputs.get("include_macos") if isinstance(inputs, dict) else None
        if str(include_macos).lower() != "true":
            errors.append("Release validation must include macOS")

    package = jobs.get("package")
    if not isinstance(package, dict) or not required_step(package):
        errors.append("Release workflow must run a required package job")
    else:
        needs = package.get("needs", [])
        needs = [needs] if isinstance(needs, str) else needs
        if not isinstance(needs, list) or "validation" not in needs:
            errors.append("Release packaging must depend on validation")
        if package.get("uses") != PACKAGE_WORKFLOW:
            errors.append("Release workflow must call the reusable package workflow")
        if "if" in package:
            errors.append("Release packaging must not bypass validation with a condition")
        inputs = package.get("with")
        include_macos = inputs.get("include_macos") if isinstance(inputs, dict) else None
        if str(include_macos).lower() != "true":
            errors.append("Release packaging must include macOS")

    release = jobs.get("release")
    if not isinstance(release, dict) or not required_step(release):
        errors.append("Release workflow must run a required release job")
        return errors
    needs = release.get("needs", [])
    needs = [needs] if isinstance(needs, str) else needs
    if not isinstance(needs, list) or "package" not in needs:
        errors.append("GitHub Release publication must depend on packaging")
    permissions = release.get("permissions")
    if not isinstance(permissions, dict) or str(permissions.get("contents")).lower() != "write":
        errors.append("GitHub Release publication requires contents: write")

    steps = release.get("steps")
    steps = steps if isinstance(steps, list) else []
    downloads_final = any(
        isinstance(step, dict)
        and str(step.get("uses", "")).startswith("actions/download-artifact@")
        and step.get("with", {}).get("pattern") == "sonimesh-*"
        for step in steps
    )
    if not downloads_final:
        errors.append("GitHub Release must download final sonimesh-* artifacts")
    publishes_release = any(
        isinstance(step, dict)
        and "gh release create" in step.get("run", "")
        and '"$GITHUB_REF_NAME"' in step.get("run", "")
        and "release/* " in step.get("run", "") + " "
        and "release/*.zip" not in step.get("run", "")
        for step in steps
    )
    if not publishes_release:
        errors.append("GitHub Release must publish independent files")
    release_scripts = "\n".join(
        step.get("run", "") for step in steps if isinstance(step, dict)
    )
    if "zip -" in release_scripts:
        errors.append("GitHub Release must not create wrapper archives")
    if not all(
        name in release_scripts and "continue" in release_scripts
        for name in ("README.txt", "BUILD-INFO.json")
    ):
        errors.append("GitHub Release must omit per-artifact metadata files")
    if (
        "short_sha" not in release_scripts
        or '"${file_name//-$short_sha-/-}"' not in release_scripts
    ):
        errors.append("GitHub Release filenames must omit the short commit")
    if '"${file_name//-lab-/-}"' not in release_scripts:
        errors.append("GitHub Release filenames must omit the lab marker")
    if (
        "SoniMesh-${GITHUB_REF_NAME}-" not in release_scripts
        or "Release asset filename does not contain the tag version" not in release_scripts
    ):
        errors.append("GitHub Release filenames must contain the tag version")
    if "gh release delete" not in release_scripts:
        errors.append("GitHub Release must replace an existing release")
    return errors


def main() -> int:
    try:
        ci_text = CI_PATH.read_text(encoding="utf-8")
        build_text = BUILD_PATH.read_text(encoding="utf-8")
        package_text = PACKAGE_PATH.read_text(encoding="utf-8")
        release_text = RELEASE_PATH.read_text(encoding="utf-8")
    except OSError as error:
        print(f"cannot read CI workflows: {error}", file=sys.stderr)
        return 2
    errors = (
        ci_wiring_errors(ci_text)
        + build_wiring_errors(build_text)
        + package_wiring_errors(package_text)
        + release_wiring_errors(release_text)
    )
    for error in errors:
        print(error, file=sys.stderr)
    if errors:
        print(f"CI wiring: {len(errors)} error(s)", file=sys.stderr)
        return 1
    print("CI wiring: ok")
    return 0


def wired_ci_document() -> dict:
    """Builds a workflow fixture containing every checker mode and build gate."""
    lines = []
    for name in discover_tools():
        lines.append(f"python tools/{name} --self-test")
        if name not in SELF_TEST_ONLY:
            lines.append(f"python tools/{name}")
    lines.extend(BUILD_COMMANDS)
    lines.append("./gradlew " + " ".join(GRADLE_TASKS) + " --no-daemon")
    return {
        "name": VALIDATION_NAME,
        "env": {"SONIMESH_BUILD_VERSION": RELEASE_VERSION_ENV},
        "on": {
            "push": {"branches": ["main"]},
            "pull_request": None,
            "workflow_dispatch": {
                "inputs": {
                    "include_macos": {
                        "required": False,
                        "type": "boolean",
                        "default": True,
                    }
                }
            },
            "workflow_call": {
                "inputs": {
                    "publish_artifacts": {"required": False, "type": "boolean", "default": False},
                    "include_macos": {"required": False, "type": "boolean", "default": True},
                }
            },
        },
        "concurrency": {
            "group": VALIDATION_CONCURRENCY_GROUP,
            "cancel-in-progress": True,
        },
        "jobs": {
            "desktop-ui": {"runs-on": "ubuntu-latest", "steps": [{"run": "\n".join(lines) + "\n"}]},
            "desktop-unix": {
                "strategy": {
                    "matrix": {
                        "include": "${{ fromJSON(inputs.include_macos && '[]' || '[]') }}"
                    }
                }
            },
        },
    }


def wired_build_document() -> dict:
    return {
        "name": BUILD_NAME,
        "on": {
            "workflow_dispatch": {
                "inputs": {
                    "include_macos": {
                        "required": False,
                        "type": "boolean",
                        "default": True,
                    }
                }
            }
        },
        "concurrency": {
            "group": BUILD_CONCURRENCY_GROUP,
            "cancel-in-progress": True,
        },
        "jobs": {
            "validation": {
                "uses": VALIDATION_WORKFLOW,
                "with": {
                    "publish_artifacts": True,
                    "include_macos": INCLUDE_MACOS_VALUE,
                },
            },
            "package": {
                "needs": ["validation"],
                "uses": PACKAGE_WORKFLOW,
                "with": {"include_macos": INCLUDE_MACOS_VALUE},
            },
        },
    }


def wired_package_document() -> dict:
    matrix = "${{ fromJSON(inputs.include_macos && '[]' || '[]') }}"
    return {
        "name": PACKAGE_NAME,
        "env": {"SONIMESH_BUILD_VERSION": RELEASE_VERSION_ENV},
        "on": {
            "workflow_call": {
                "inputs": {
                    "include_macos": {
                        "required": False,
                        "type": "boolean",
                        "default": True,
                    }
                }
            }
        },
        "jobs": {
            "desktop": {"strategy": {"matrix": {"platform": matrix}}},
            "publish": {"strategy": {"matrix": {"platform": matrix}}},
        },
    }


def wired_release_document() -> dict:
    return {
        "name": RELEASE_NAME,
        "on": {"push": {"tags": ["*"]}},
        "concurrency": {
            "group": RELEASE_CONCURRENCY_GROUP,
            "cancel-in-progress": True,
        },
        "jobs": {
            "validation": {
                "uses": VALIDATION_WORKFLOW,
                "with": {
                    "publish_artifacts": True,
                    "include_macos": True,
                },
            },
            "package": {
                "needs": ["validation"],
                "uses": PACKAGE_WORKFLOW,
                "with": {"include_macos": True},
            },
            "release": {
                "needs": ["package"],
                "runs-on": "ubuntu-latest",
                "permissions": {"contents": "write"},
                "steps": [
                    {
                        "uses": "actions/download-artifact@fixture",
                        "with": {"pattern": "sonimesh-*", "path": "release-assets"},
                    },
                    {
                        "run": (
                            "case \"$file_name\" in "
                            "README.txt|BUILD-INFO.json|SHA256SUMS) continue;; esac\n"
                            "short_sha=\"${GITHUB_SHA:0:7}\"\n"
                            'file_name="${file_name//-$short_sha-/-}"\n'
                            'file_name="${file_name//-lab-/-}"\n'
                            'if [[ "$file_name" == SoniMesh-* && "$file_name" != "SoniMesh-${GITHUB_REF_NAME}-"* ]]; then\n'
                            '  echo "Release asset filename does not contain the tag version: $source" >&2\n'
                            '  exit 1\n'
                            'fi\n'
                            'cp "$source" "release/$destination"'
                        ),
                    },
                    {
                        "run": (
                            'gh release delete "$GITHUB_REF_NAME" --yes\n'
                            "gh release create \"$GITHUB_REF_NAME\" "
                            "release/* --verify-tag"
                        )
                    },
                ],
            },
        },
    }


def wired_ci_text() -> str:
    return yaml.safe_dump(wired_ci_document())


def wired_build_text() -> str:
    return yaml.safe_dump(wired_build_document())


def wired_package_text() -> str:
    return yaml.safe_dump(wired_package_document())


def wired_release_text() -> str:
    return yaml.safe_dump(wired_release_document())


class CiWiringTests(unittest.TestCase):
    def setUp(self) -> None:
        self.workflow = wired_ci_document()
        self.build = wired_build_document()
        self.package = wired_package_document()
        self.release = wired_release_document()
        self.job = self.workflow["jobs"]["desktop-ui"]
        self.step = self.job["steps"][0]

    def errors(self) -> list[str]:
        return ci_wiring_errors(yaml.safe_dump(self.workflow))

    def build_errors(self) -> list[str]:
        return build_wiring_errors(yaml.safe_dump(self.build))

    def package_errors(self) -> list[str]:
        return package_wiring_errors(yaml.safe_dump(self.package))

    def release_errors(self) -> list[str]:
        return release_wiring_errors(yaml.safe_dump(self.release))

    def test_accepts_a_fully_wired_ci_step(self) -> None:
        self.assertEqual(ci_wiring_errors(wired_ci_text()), [])

    def test_reports_a_missing_tool(self) -> None:
        missing = discover_tools()[0]
        self.step["run"] = self.step["run"].replace(f"python tools/{missing} --self-test", "")
        self.assertIn(f"CI does not run {missing} --self-test", self.errors())

    def test_reports_a_missing_normal_mode(self) -> None:
        name = next(name for name in discover_tools() if name not in SELF_TEST_ONLY)
        self.step["run"] = self.step["run"].replace(f"python tools/{name}\n", "")
        self.assertIn(f"CI does not run {name} in normal mode", self.errors())

    def test_reports_a_stale_ci_reference(self) -> None:
        self.step["run"] += "python tools/check_removed.py --self-test\n"
        self.assertIn(
            "CI references tools that do not exist: check_removed.py",
            self.errors(),
        )

    def test_hardware_bound_tools_still_require_self_tests(self) -> None:
        for name in SELF_TEST_ONLY:
            with self.subTest(name=name):
                self.step["run"] = self.step["run"].replace(f"python tools/{name} --self-test\n", "")
                self.assertIn(f"CI does not run {name} --self-test", self.errors())

    def test_reports_each_missing_build_command(self) -> None:
        for command in BUILD_COMMANDS:
            with self.subTest(command=command):
                self.step["run"] = self.step["run"].replace(f"{command}\n", "")
                self.assertIn(f"CI is missing build command: {command}", self.errors())

    def test_reports_each_missing_gradle_task(self) -> None:
        for task in GRADLE_TASKS:
            with self.subTest(task=task):
                self.step["run"] = self.step["run"].replace(f" {task} ", " ")
                self.assertIn(f"CI is missing Gradle task: {task}", self.errors())

    def test_gradle_task_in_comment_does_not_satisfy_gate(self) -> None:
        self.step["run"] = self.step["run"].replace(" testDebugUnitTest ", " ")
        self.step["run"] += "# ./gradlew testDebugUnitTest\n"
        self.assertIn("CI is missing Gradle task: testDebugUnitTest", self.errors())

    def test_comments_cannot_supply_any_build_gate(self) -> None:
        for command in BUILD_COMMANDS:
            self.step["run"] = self.step["run"].replace(command, "# " + command)
        for command in BUILD_COMMANDS:
            self.assertIn(f"CI is missing build command: {command}", self.errors())

    def test_comment_cannot_supply_checker(self) -> None:
        name = discover_tools()[0]
        self.step["run"] = self.step["run"].replace(f"python tools/{name}", f"# python tools/{name}")
        self.assertIn(f"CI does not run {name} --self-test", self.errors())

    def test_step_name_and_env_are_not_commands(self) -> None:
        self.step["name"] = self.step.pop("run")
        self.step["env"] = {"EXAMPLE": self.step["name"]}
        self.assertIn("CI is missing build command: npm test", self.errors())

    def test_echo_is_not_a_build_gate(self) -> None:
        self.step["run"] = self.step["run"].replace("npm test\n", 'echo "npm test"\n')
        self.assertIn("CI is missing build command: npm test", self.errors())

    def test_disabled_job_or_step_cannot_supply_gates(self) -> None:
        for target in (self.job, self.step):
            for condition in (False, "${{ false }}", "${{ false }}\n"):
                with self.subTest(target=target is self.job, condition=condition):
                    target["if"] = condition
                    self.assertIn("CI is missing build command: npm test", self.errors())
            del target["if"]

    def test_optional_job_or_step_cannot_supply_gates(self) -> None:
        for target in (self.job, self.step):
            target["continue-on-error"] = True
            self.assertIn("CI is missing build command: npm test", self.errors())
            del target["continue-on-error"]

    def test_inline_comments_and_report_arguments_are_allowed(self) -> None:
        self.step["run"] = self.step["run"].replace("npm test\n", "npm test -- --reporter=junit # CI report\n")
        self.assertEqual(self.errors(), [])

    def test_crlf_and_folded_run_steps_are_supported(self) -> None:
        self.assertEqual(ci_wiring_errors(wired_ci_text().replace("\n", "\r\n")), [])
        self.assertEqual(workflow_commands("jobs:\n  test:\n    steps:\n      - run: >-\n          npm\n          test\n"), [["npm", "test"]])

    def test_duplicate_yaml_keys_are_rejected(self) -> None:
        self.assertIn("duplicate", ci_wiring_errors("jobs: {}\njobs: {}\n")[0])

    def test_malformed_yaml_is_reported(self) -> None:
        self.assertTrue(ci_wiring_errors("jobs: [")[0].startswith("cannot inspect CI workflow:"))

    def test_ci_push_is_limited_to_main(self) -> None:
        self.workflow["on"]["push"]["branches"] = ["*"]
        self.assertIn("CI push trigger must be limited to main", self.errors())

    def test_ci_does_not_publish_artifacts_by_default(self) -> None:
        self.workflow["on"]["workflow_call"]["inputs"]["publish_artifacts"]["default"] = True
        self.assertIn("CI must not publish artifacts by default", self.errors())

    def test_validation_include_macos_defaults_on(self) -> None:
        self.workflow["on"]["workflow_call"]["inputs"]["include_macos"]["default"] = False
        self.assertIn(
            "Validation CI workflow_call input include_macos must default to true",
            self.errors(),
        )

    def test_validation_desktop_matrix_can_omit_macos(self) -> None:
        self.workflow["jobs"]["desktop-unix"]["strategy"]["matrix"]["include"] = "[]"
        self.assertIn(
            "Validation CI desktop matrix must gate macOS with include_macos",
            self.errors(),
        )

    def test_validation_concurrency_group_is_responsibility_scoped(self) -> None:
        self.workflow["concurrency"]["group"] = "Validation CI-${{ github.ref }}"
        self.assertIn(
            f"Validation CI concurrency group must be {VALIDATION_CONCURRENCY_GROUP}",
            self.errors(),
        )

    def test_build_and_validation_concurrency_groups_are_distinct(self) -> None:
        self.build["concurrency"]["group"] = VALIDATION_CONCURRENCY_GROUP
        self.assertIn(
            f"Build CI concurrency group must be {BUILD_CONCURRENCY_GROUP}",
            self.build_errors(),
        )

    def test_workflow_display_names_are_stable(self) -> None:
        self.workflow["name"] = "CI"
        self.build["name"] = "Release"
        self.assertIn("Validation CI must be named Validation CI", self.errors())
        self.assertIn("Build CI must be named Build CI", self.build_errors())

    def test_ci_must_export_tagged_build_version(self) -> None:
        self.workflow["env"].pop("SONIMESH_BUILD_VERSION")
        self.assertIn("Validation CI must export the tagged build version", self.errors())

    def test_cargo_building_without_running_tests_is_not_a_gate(self) -> None:
        command = "cargo test --locked --workspace --all-targets --all-features"
        self.step["run"] = self.step["run"].replace(command, command + " --no-run")
        self.assertIn(f"CI is missing build command: {command}", self.errors())

    def test_excluded_gradle_task_is_not_a_gate(self) -> None:
        original = self.step["run"]
        for exclusion in ("-x testDebugUnitTest", "--exclude-task testDebugUnitTest", "--exclude-task=testDebugUnitTest"):
            with self.subTest(exclusion=exclusion):
                self.step["run"] = original.replace("--no-daemon", "--no-daemon " + exclusion)
                self.assertIn("CI is missing Gradle task: testDebugUnitTest", self.errors())

    def test_gradle_dry_run_is_not_a_gate(self) -> None:
        self.step["run"] = self.step["run"].replace("--no-daemon", "--no-daemon --dry-run")
        self.assertIn("CI is missing Gradle task: testDebugUnitTest", self.errors())

    def test_stale_nested_checker_reference_is_reported(self) -> None:
        self.step["run"] += "python tools/typo/check_ci_wiring.py\n"
        self.assertIn("CI references tools that do not exist: typo/check_ci_wiring.py", self.errors())

    def test_build_workflow_cannot_run_on_push(self) -> None:
        self.build["on"]["push"] = {}
        self.assertIn("Build workflow must be manual-only", self.build_errors())

    def test_build_validation_must_publish_artifacts(self) -> None:
        self.build["jobs"]["validation"]["with"]["publish_artifacts"] = False
        self.assertIn("Build validation must publish artifacts", self.build_errors())

    def test_build_must_forward_include_macos_to_both_reusable_workflows(self) -> None:
        self.build["jobs"]["validation"]["with"]["include_macos"] = True
        self.build["jobs"]["package"]["with"]["include_macos"] = False
        errors = self.build_errors()
        self.assertIn("Build validation must forward include_macos", errors)
        self.assertIn("Build packaging must forward include_macos", errors)

    def test_build_package_must_depend_on_validation(self) -> None:
        self.build["jobs"]["package"]["needs"] = []
        self.assertIn("Build packaging must depend on validation", self.build_errors())

    def test_build_package_cannot_bypass_validation(self) -> None:
        self.build["jobs"]["package"]["if"] = "always()"
        self.assertIn("Build packaging must not bypass validation with a condition", self.build_errors())

    def test_build_workflow_fixture_is_valid(self) -> None:
        self.assertEqual(build_wiring_errors(wired_build_text()), [])

    def test_package_include_macos_defaults_on(self) -> None:
        self.package["on"]["workflow_call"]["inputs"]["include_macos"]["default"] = False
        self.assertIn(
            "Package CI workflow_call input include_macos must default to true",
            self.package_errors(),
        )

    def test_package_matrices_gate_macos(self) -> None:
        self.package["jobs"]["desktop"]["strategy"]["matrix"]["platform"] = "[]"
        self.package["jobs"]["publish"]["strategy"]["matrix"]["platform"] = "[]"
        errors = self.package_errors()
        self.assertIn(
            "Package CI desktop matrix must gate macOS with include_macos",
            errors,
        )
        self.assertIn(
            "Package CI publish matrix must gate macOS with include_macos",
            errors,
        )

    def test_package_workflow_fixture_is_valid(self) -> None:
        self.assertEqual(package_wiring_errors(wired_package_text()), [])

    def test_package_must_export_tagged_build_version(self) -> None:
        self.package["env"].pop("SONIMESH_BUILD_VERSION")
        self.assertIn("Package CI must export the tagged build version", self.package_errors())

    def test_release_workflow_fixture_is_valid(self) -> None:
        self.assertEqual(release_wiring_errors(wired_release_text()), [])

    def test_release_workflow_requires_tag_push(self) -> None:
        self.release["on"]["push"]["tags"] = ["v*"]
        self.assertIn("Release workflow must run only on pushed tags", self.release_errors())

    def test_release_publication_requires_write_permission(self) -> None:
        self.release["jobs"]["release"]["permissions"]["contents"] = "read"
        self.assertIn(
            "GitHub Release publication requires contents: write",
            self.release_errors(),
        )

    def test_release_cannot_create_before_packaging(self) -> None:
        self.release["jobs"]["release"]["needs"] = ["validation"]
        self.assertIn(
            "GitHub Release publication must depend on packaging",
            self.release_errors(),
        )

    def test_release_must_publish_independent_files(self) -> None:
        self.release["jobs"]["release"]["steps"][-1]["run"] = "echo skip"
        self.assertIn(
            "GitHub Release must publish independent files",
            self.release_errors(),
        )

    def test_release_must_not_wrap_assets_in_zip(self) -> None:
        self.release["jobs"]["release"]["steps"].insert(
            1, {"run": 'zip -qr "release/assets.zip" .'}
        )
        self.assertIn(
            "GitHub Release must not create wrapper archives",
            self.release_errors(),
        )

    def test_release_must_omit_per_artifact_metadata(self) -> None:
        self.release["jobs"]["release"]["steps"][1]["run"] = (
            'cp "$source" "release/$destination"'
        )
        self.assertIn(
            "GitHub Release must omit per-artifact metadata files",
            self.release_errors(),
        )

    def test_release_filenames_must_omit_short_commit(self) -> None:
        self.release["jobs"]["release"]["steps"][1]["run"] = (
            "case \"$file_name\" in "
            "README.txt|BUILD-INFO.json|SHA256SUMS) continue;; esac\n"
            'cp "$source" "release/$destination"'
        )
        self.assertIn(
            "GitHub Release filenames must omit the short commit",
            self.release_errors(),
        )

    def test_release_filenames_must_omit_lab_marker(self) -> None:
        self.release["jobs"]["release"]["steps"][1]["run"] = (
            "case \"$file_name\" in "
            "README.txt|BUILD-INFO.json|SHA256SUMS) continue;; esac\n"
            "short_sha=\"${GITHUB_SHA:0:7}\"\n"
            'file_name="${file_name//-$short_sha-/-}"\n'
            "gh release delete \"$GITHUB_REF_NAME\" --yes"
        )
        self.assertIn(
            "GitHub Release filenames must omit the lab marker",
            self.release_errors(),
        )

    def test_release_filenames_must_include_tag_version(self) -> None:
        self.release["jobs"]["release"]["steps"][1]["run"] = (
            'cp "$source" "release/$destination"\n'
        )
        self.assertIn(
            "GitHub Release filenames must contain the tag version",
            self.release_errors(),
        )

    def test_release_must_replace_an_existing_release(self) -> None:
        self.release["jobs"]["release"]["steps"][1]["run"] = (
            "case \"$file_name\" in "
            "README.txt|BUILD-INFO.json|SHA256SUMS) continue;; esac\n"
            "short_sha=\"${GITHUB_SHA:0:7}\"\n"
            'file_name="${file_name//-$short_sha-/-}"\n'
            'file_name="${file_name//-lab-/-}"'
        )
        self.release["jobs"]["release"]["steps"][2]["run"] = (
            'gh release create "$GITHUB_REF_NAME" release/* --verify-tag'
        )
        self.assertIn(
            "GitHub Release must replace an existing release",
            self.release_errors(),
        )

    def test_release_must_download_final_packages(self) -> None:
        self.release["jobs"]["release"]["steps"][0]["with"]["pattern"] = "candidate-*"
        self.assertIn(
            "GitHub Release must download final sonimesh-* artifacts",
            self.release_errors(),
        )

    def test_native_ui_build_does_not_replace_the_ui_matrix_build(self) -> None:
        self.step["run"] = self.step["run"].replace("npm run build\n", "")
        self.workflow["jobs"]["desktop-native"] = {"steps": [{"run": "npm run build"}]}
        self.assertIn("CI is missing build command: npm run build", self.errors())


if __name__ == "__main__":
    if "--self-test" in sys.argv:
        sys.argv.remove("--self-test")
        unittest.main()
    else:
        raise SystemExit(main())
