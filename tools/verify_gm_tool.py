"""构建并验证 GM Tool，冻结专用服务端副本以免并行开发覆盖测试可执行文件。"""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]


def run(command, cwd=ROOT, env=None):
    """验证命令失败立即退出，不以被跳过的测试作为验收成功。"""
    subprocess.run(command, cwd=cwd, env=env, check=True)


def main():
    """临时数据库由各测试自行创建，构建目录中只保留可复用的独立测试副本。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--no-build', action='store_true')
    parser.add_argument('--web', action='store_true')
    args = parser.parse_args()
    if not args.no_build:
        npm = shutil.which('npm')
        if not npm:
            parser.error('需要安装 Node.js 与 npm')
        if not (ROOT/'gm-tool/node_modules').is_dir():
            run([npm, 'ci', '--no-audit', '--no-fund'], ROOT/'gm-tool')
        run([npm, 'run', 'build'], ROOT/'gm-tool')
        run(['cargo', 'build', '-p', 'dnf-server', '--features', 'gm-api', '--locked'])
    source = ROOT/'target/debug'/('dnf-server.exe' if os.name == 'nt' else 'dnf-server')
    content = source.read_bytes()
    digest = hashlib.sha256(content).hexdigest()
    directory = ROOT/'artifacts/gm-tool-tests'
    directory.mkdir(exist_ok=True)
    binary = directory/(digest[:16]+'-'+source.name)
    if not binary.exists():
        binary.write_bytes(content)
        if os.name != 'nt':
            binary.chmod(0o755)
    assert hashlib.sha256(binary.read_bytes()).hexdigest() == digest
    help_text = subprocess.check_output([str(binary), '--help'], text=True, encoding='utf8')
    if '--gm-api-listen' not in help_text:
        parser.error('服务端没有 gm-api feature，请重新构建后再验证')
    if not (ROOT/'gm-tool/dist/index.html').is_file():
        parser.error('缺少 gm-tool/dist，请先构建 Web')
    env = dict(os.environ, DNF_TEST_SERVER=str(binary))
    run([sys.executable, '-X', 'utf8', 'tools/gm_inventory_evidence.py', '--check'], env=env)
    run([sys.executable, '-X', 'utf8', '-m', 'unittest', 'discover', '-s', 'tests', '-p', 'test_gm_tool.py', '-v'], env=env)
    run([sys.executable, '-X', 'utf8', '-m', 'unittest', 'discover', '-s', 'tests', '-p', 'test_gm_task.py', '-v'], env=env)
    if args.web:
        run([sys.executable, '-X', 'utf8', 'tools/verify_gm_web.py'], env=env)
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
