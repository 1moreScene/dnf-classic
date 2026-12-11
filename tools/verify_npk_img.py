"""用独立 Python 读取器核对 Rust NPK/IMG、固定 EXE 证据与全部本地资源。"""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import time
from pathlib import Path

from exe_disasm import ROOT
from version_manifest import load_sources
from npk_source_state import installed_source_state, verify_current_edits

sys.path.insert(0, str(ROOT / "tests"))
from reference_npk import scan

def main() -> int:
    """运行原生检查、CLI 测试及全量独立比对，保留已知来源错误但不修改基准。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / "artifacts/npk-img-verification.json")
    args = parser.parse_args()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ, PYTHONIOENCODING="utf-8")
    binary = ROOT / "target/debug" / ("npk-tool.exe" if os.name == "nt" else "npk-tool")
    env["NPK_TOOL"] = str(binary)
    steps = []
    result = dict(schema_version=2, passed=False, steps=steps,
                  scope="Rust parser, CLI, all local NPK payloads and supported IMG frame metadata; per-pack pixel samples, no GPU rendering validation")

    def run(label: str, command: list[str], allowed=(0,), timeout=300):
        """执行检查并记录真实退出码；只有列明的已知诊断允许非零状态。"""
        print(f"\n=== {label} ===", flush=True)
        started = time.monotonic()
        process = subprocess.run(command, cwd=ROOT, env=env, capture_output=True, timeout=timeout)
        stdout = process.stdout.decode("utf-8", errors="replace")
        stderr = process.stderr.decode("utf-8", errors="replace")
        if label != "Rust full NPK/IMG scan":
            print(stdout, end="", flush=True)
        print(stderr, end="", flush=True)
        steps.append(dict(check=label, command=command, exit_code=process.returncode,
                          passed=process.returncode in allowed, seconds=round(time.monotonic() - started, 3)))
        if process.returncode not in allowed:
            raise RuntimeError(f"{label} failed ({process.returncode})")
        return process

    try:
        run("Rust formatting", ["cargo", "fmt", "--all", "--", "--check"])
        run("Rust clippy", ["cargo", "clippy", "--workspace", "--all-targets", "--locked", "--offline", "--", "-D", "warnings"])
        run("Rust build", ["cargo", "build", "--workspace", "--locked", "--offline"])
        run("Compression 1 fixed EXE evidence", [sys.executable, "-X", "utf8", "tools/img_compression1_evidence.py", "--check"])
        run("Compression 1 restricted instruction traces", [sys.executable, "-X", "utf8", "tools/img_compression1_trace.py", "--output", str(args.output.parent / "img-compression-1-trace.json")])
        run("Python fixtures, real samples and EXE evidence", [sys.executable, "-X", "utf8", "-m", "unittest", "discover", "-s", "tests", "-p", "test_npk_img*.py", "-v"])
        client = load_sources()["client"]
        state = installed_source_state(client)
        result["source_profile"] = state["profile"]
        verify_current_edits(client, state)
        expected_exit = 1 if state["diagnostics"] else 0
        native = run("Rust full NPK/IMG scan", [str(binary), "scan", str(client)], allowed=(expected_exit,), timeout=600)
        actual = json.loads(native.stdout)
        (args.output.parent / "npk-img-rust-scan.json").write_text(json.dumps(actual, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        print("\n=== Independent Python full NPK/IMG comparison ===", flush=True)
        started = time.monotonic()
        expected = scan(client)
        (args.output.parent / "npk-img-python-scan.json").write_text(json.dumps(expected, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        same = actual == expected
        steps.append(dict(check="Independent Python full comparison", passed=same, seconds=round(time.monotonic() - started, 3)))
        if not same:
            differing = [a["path"] for a, b in zip(actual["packs"], expected["packs"]) if a != b]
            raise RuntimeError(f"Rust and Python reports differ: {differing[:10]}; reports retained in artifacts")
        if actual["errors"] != state["diagnostics"]:
            raise RuntimeError(f"Unexpected source diagnostics: {actual['errors']}")
        baseline = {path: (entry["bytes"], entry["sha256"]) for path, entry in state["current"].items()}
        measured = {p["path"]: (p["bytes"], p["sha256"]) for p in actual["packs"]}
        if measured != baseline:
            raise RuntimeError("NPK source hashes differ from declared source version; baseline not modified")
        steps.append(dict(check="All NPK hashes match declared version", passed=True, files=len(measured), recorded_edits=len(state["changes"])))
        installed = run("Installed Rust targets", ["rustup", "target", "list", "--installed"]).stdout.decode().splitlines()
        for target in ("aarch64-apple-darwin", "x86_64-apple-darwin"):
            if target in installed:
                run(f"Compile check {target}", ["cargo", "check", "--workspace", "--all-targets", "--locked", "--offline", "--target", target])
        result.update(passed=True, scan_reproducible=True, npk_files=len(actual["packs"]),
                      indexed_entries=sum(p["entries"] for p in actual["packs"]),
                      img_files=sum(p["images"] for p in actual["packs"]),
                      parsed_img_files=sum(p["parsed_images"] for p in actual["packs"]),
                      parsed_frame_records=sum(p["frames"] for p in actual["packs"]),
                      pixel_samples=sum(len(p["pixel_samples"]) for p in actual["packs"]),
                      decoded_pixel_samples=sum(not s["empty"] for p in actual["packs"] for s in p["pixel_samples"].values()),
                      compression1_instruction_states=6,
                      compression1_source_frame_records=sum(v for p in actual["packs"] for k, v in p["frame_statistics"].items() if k.endswith(":compression=1")),
                      source_img_diagnostics=actual["errors"])
    except (OSError, ValueError, RuntimeError, subprocess.TimeoutExpired) as error:
        result["error"] = str(error)
        print(f"ERROR: {error}", file=sys.stderr, flush=True)
    args.output.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({key: value for key, value in result.items() if key != "steps"}, ensure_ascii=False, indent=2))
    return 0 if result["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
