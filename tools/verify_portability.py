"""在无旧配置、个人技能和历史 artifacts 的新目录中验证开发依赖。"""
from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from version_manifest import ROOT, load_sources
from resource_inventory import inventory


def main() -> int:
    """只复制 Git 跟踪的客户端输入，重建后再对照工作区并执行完整 Python 测试。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--font-dir", type=Path, action="append", default=[])
    args = parser.parse_args()
    client = load_sources()["client"]
    artifacts = ROOT / "artifacts"
    artifacts.mkdir(exist_ok=True)
    report = dict(passed=False, scope="rebuilt from Citris-60 and repository inputs, compared against existing assets, reused compiled binaries")
    environment = dict(os.environ, PYTHONIOENCODING="utf-8")
    for name in ("CITRIS_CLIENT", "CITRIS_SERVER", "PVF_TOOL", "NPK_TOOL", "CITRIS_TEST_PVF", "PYTHONPATH"):
        environment.pop(name, None)
    temporary = tempfile.TemporaryDirectory(prefix="portability-", dir=artifacts)
    checkout = Path(temporary.name).resolve()
    if not checkout.is_relative_to(artifacts.resolve()):
        raise ValueError("隔离目录必须位于项目 artifacts 内")
    log_path = artifacts / "portability.log"
    try:
        for name in ("tools", "tests", "docs", "raw-exe", "references", ".agents", "crates"):
            shutil.copytree(ROOT / name, checkout / name, ignore=shutil.ignore_patterns("__pycache__", "*.pyc"))
        for name, record in inventory().items():
            if record.producer == "git":
                dest = checkout / "dnf-client" / name
                dest.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(ROOT / "dnf-client" / name, dest)
        for name in ("Cargo.toml", "Cargo.lock", "requirements-dev.txt", "requirements-resources.txt", "README.md"):
            shutil.copyfile(ROOT / name, checkout / name)
        (checkout / "config").mkdir()
        for source in (ROOT / "config").glob("*.etc"):
            shutil.copyfile(source, checkout / "config" / source.name)
        # 本检查验证迁移后的数据和脚本依赖；编译由现有构建检查独立负责。
        suffix = ".exe" if os.name == "nt" else ""
        binaries = ["dnf-client", "pvf-tool", "npk-tool"]
        binaries.extend("examples/" + path.stem for path in sorted((ROOT / "crates/client/examples").glob("*.rs")))
        for name in binaries:
            relative = Path("target/debug") / (name + suffix)
            (checkout / relative).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(ROOT / relative, checkout / relative)
        with log_path.open("wb") as log:
            fonts = [arg for path in args.font_dir for arg in ("--font-dir", str(path.expanduser().resolve()))]
            subprocess.run([sys.executable, "tools/rebuild_resources.py", "--client", str(client), *fonts],
                           cwd=checkout, env=environment, stdout=log, stderr=log, check=True, timeout=900)
            subprocess.run([sys.executable, "tools/compare_resources.py", "--reference", str(ROOT / "dnf-client"),
                            "--actual", "dnf-client", "--report", "comparison", "--allow-font-path"],
                           cwd=checkout, env=environment, stdout=log, stderr=log, check=True, timeout=300)
            report["comparison"] = json.loads((checkout / "comparison/summary.json").read_bytes())
            environment["CITRIS_TEST_PVF"] = str(client / "Script.pvf")
            # 先校验实际迁移的正文，再从原版在空目录重建地下城增量，防止旧包掩盖漏项。
            for command in (["tools/verify_client_resources.py"], ["tools/dungeon_entry_resources.py", "--check"]):
                subprocess.run([sys.executable, *command], cwd=checkout, env=environment,
                               stdout=log, stderr=log, check=True, timeout=900)
            code = ("import json,sys,unittest; "
                    "suite=unittest.defaultTestLoader.discover('tests'); "
                    "result=unittest.TextTestRunner(verbosity=2,failfast=True).run(suite); "
                    "print(json.dumps(dict(tests=result.testsRun,skipped=len(result.skipped)))); "
                    "sys.exit(0 if result.wasSuccessful() and not result.skipped else 1)")
            subprocess.run([sys.executable, "-X", "utf8", "-c", code], cwd=checkout, env=environment,
                           stdout=log, stderr=log, check=True, timeout=900)
            subprocess.run([sys.executable, "-X", "utf8", "-m", "unittest", "discover", "-s",
                            ".agents/skills/dnf-npk-maintenance/scripts", "-p", "test_npk_maintenance.py", "-v"],
                           cwd=checkout, env=environment, stdout=log, stderr=log, check=True, timeout=120)
            # 不传 --maintenance，核对默认工具确实来自迁移后的仓库。
            subprocess.run([sys.executable, "tools/ui_resources.py", "--output", str(checkout / "rebuilt-assets")],
                           cwd=checkout, env=environment, stdout=log, stderr=log, check=True, timeout=180)
        report["passed"] = True
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        report["error"] = str(error)
    finally:
        temporary.cleanup()
    report["log"] = log_path.relative_to(ROOT).as_posix()
    (artifacts / "portability.json").write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report, ensure_ascii=False, indent=2))
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
