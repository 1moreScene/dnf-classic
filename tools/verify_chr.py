"""通过 Python 运行 CHR 证据、完整声明比较及选角 Rest 消费者回归检查。"""
from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]


def main():
    """记录真实退出状态和日志；所有检查只读取原资源，临时归档由测试独占管理。"""
    folder = ROOT / 'artifacts/chr'
    folder.mkdir(parents=True, exist_ok=True)
    report = dict(passed=False, steps=[])
    target = ROOT / 'target/chr-verification'
    suffix = '.exe' if os.name == 'nt' else ''
    env = dict(os.environ, PYTHONIOENCODING='utf-8', PYTHONPATH=str(ROOT / 'tests'),
               CARGO_TARGET_DIR=str(target), PVF_TOOL=str(target / 'debug' / ('pvf-tool' + suffix)),
               DNF_TEST_CLIENT=str(target / 'debug' / ('dnf-client' + suffix)),
               DNF_TEST_SERVER=str(target / 'debug' / ('dnf-server' + suffix)))
    report['target_directory'] = target.relative_to(ROOT).as_posix()

    def run(label, command):
        """逐项执行验证并保存日志，失败后保留报告，不继续声称后续检查通过。"""
        started = time.monotonic()
        result = subprocess.run(command, cwd=ROOT, capture_output=True, timeout=600, env=env)
        path = folder / f'check-{len(report["steps"]):02}.log'
        path.write_bytes(result.stdout + result.stderr)
        step = dict(check=label, exit_code=result.returncode, seconds=round(time.monotonic() - started, 3), log=path.relative_to(ROOT).as_posix())
        report['steps'].append(step)
        print(json.dumps(step, ensure_ascii=False), flush=True)
        if result.returncode:
            raise RuntimeError(f'{label} failed; see {path.relative_to(ROOT)}')

    try:
        run('Rust formatting', ['cargo', 'fmt', '--all', '--', '--check'])
        run('Rust clippy', ['cargo', 'clippy', '--workspace', '--all-targets', '--locked', '--offline', '--', '-D', 'warnings'])
        run('Rust workspace build', ['cargo', 'build', '--workspace', '--all-targets', '--locked', '--offline'])
        run('Fixed CHR EXE evidence', [sys.executable, '-X', 'utf8', 'tools/chr_evidence.py', '--check'])
        run('CHR declarations and malformed inputs', [sys.executable, '-X', 'utf8', '-m', 'unittest', 'discover', '-s', 'tests', '-p', 'test_chr.py', '-v'])
        run('Existing LAY and equipment parsing', [sys.executable, '-X', 'utf8', '-m', 'unittest', 'discover', '-s', 'tests', '-p', 'test_character_scripts.py', '-v'])
        run('Character selection Rest consumer', [sys.executable, '-X', 'utf8', '-m', 'unittest', 'test_character_comparison.CharacterComparisonTests.test_selection_rest_animation_and_character_text', '-v'])
        report['passed'] = True
    except (OSError, RuntimeError, subprocess.TimeoutExpired) as error:
        report['error'] = str(error)
        print(str(error), file=sys.stderr)
    (folder / 'verification.json').write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    return 0 if report['passed'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
