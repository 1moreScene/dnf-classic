"""Run reproducible source, Rust, fixture and full real-PVF checks from Python."""
from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from version_manifest import ROOT, load_sources


# 处理命令行入口并返回明确的成功或失败状态。
def main() -> int:
    # 统一执行构建、版本检查和独立资源验证，并保留所有检查结果。
    sources = load_sources()
    steps = []
    env = dict(os.environ, PYTHONIOENCODING="utf-8", CITRIS_TEST_PVF=str(sources["client"] / "Script.pvf"))

    # 解析命令行参数并调用对应的资源读取或验证功能。
    def run(label: str, command: list[str], timeout: int = 300, required: bool = True) -> None:
        # 构建失败阻止后续执行，独立的版本差异则记录后继续测试。
        print(f"\n=== {label} ===", flush=True)
        started = time.monotonic()
        result = subprocess.run(command, cwd=ROOT, env=env, timeout=timeout)
        steps.append(dict(check=label, command=command, exit_code=result.returncode,
                          seconds=round(time.monotonic() - started, 3)))
        if result.returncode and required:
            raise RuntimeError(f"{label} failed ({result.returncode})")

    try:
        run("Rust formatting", ["cargo", "fmt", "--all", "--", "--check"])
        run("Rust clippy", ["cargo", "clippy", "--workspace", "--all-targets", "--locked", "--", "-D", "warnings"])
        run("Rust build", ["cargo", "build", "--workspace", "--all-targets", "--locked"])
        run("Version manifest", [sys.executable, "tools/version_manifest.py", "--check"], required=False)
        binary = ROOT / "target/debug" / ("pvf-tool.exe" if os.name == "nt" else "pvf-tool")
        env["PVF_TOOL"] = str(binary)
        with tempfile.TemporaryDirectory(prefix="dnf-pvf-verify-") as folder:
            output = Path(folder) / "inventory"
            run("Full CRC32 scan and inventory regeneration", [str(binary), "inventory", env["CITRIS_TEST_PVF"], str(output)])
            expected = ROOT / "docs/pvf-script/generated"
            actual_files = {p.relative_to(output): p.read_bytes() for p in output.rglob("*") if p.is_file()}
            expected_files = {p.relative_to(expected): p.read_bytes() for p in expected.rglob("*") if p.is_file()}
            if actual_files != expected_files:
                raise RuntimeError("Generated inventory differs from docs/pvf-script/generated; baseline not modified")
            steps.append(dict(check="Inventory reproducibility", exit_code=0, files=len(actual_files)))
        run("Python fixtures and independent full-PVF comparison", [sys.executable, "-m", "unittest", "discover", "-s", "tests", "-v"])
        success = all(step["exit_code"] == 0 for step in steps)
    except (RuntimeError, OSError, subprocess.TimeoutExpired) as error:
        print(f"ERROR: {error}", file=sys.stderr)
        steps.append(dict(check="verification_error", error=str(error), exit_code=1))
        success = False
    artifacts = ROOT / "artifacts"
    artifacts.mkdir(exist_ok=True)
    (artifacts / "verification.json").write_text(json.dumps(dict(passed=success, steps=steps), indent=2) + "\n", encoding="utf-8")
    print("\nPASS all checks" if success else "\nFAIL verification", flush=True)
    return 0 if success else 1


if __name__ == "__main__":
    raise SystemExit(main())
