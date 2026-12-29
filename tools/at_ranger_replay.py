"""女漫游整组客户端回放，运行前后核对本次使用的清单、实际包和帧。"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tests'))
from test_at_ranger_cut import AtRangerCut
from test_at_ranger_dance import RandomShoot
from test_at_ranger_sonic import ReplayTest
from test_at_ranger_touch import AtRangerTouch

FRAMES = {
    'DNF_AT_RANGER_TOUCH_FRAMES': 'touch',
    'DNF_AT_RANGER_CUT_FRAMES': 'wide',
    'DNF_AT_RANGER_SONIC_FRAMES': 'sonic',
    'DNF_AT_GUNNER_FRAMES': 'dance-f',
    'DNF_GUNNER_FRAMES': 'dance-m',
}


def digest(path):
    """用整个文件的内容校验，不能用名称和修改时间代替。"""
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def snapshot(root):
    """预先检查成品清单的所有完整包，对给出偏移和长度的条目再逐个校验。"""
    manifests, packages, count = {}, {}, 0
    for path in sorted(root.glob('*.json')):
        data = path.read_bytes()
        document = json.loads(data)
        if not isinstance(document, dict) or 'packages' not in document:
            continue
        manifests[path.name] = hashlib.sha256(data).hexdigest()
        for package in document['packages']:
            key = package.get('output') or package['path']
            source = root / key
            if key not in packages:
                packages[key] = digest(source)
            if packages[key] != package['sha256']:
                raise ValueError(f'{path.name} 与 {key} 摘要不符')
            with source.open('rb') as stream:
                entries = package.get('entries', [])
                for entry in entries.values() if isinstance(entries, dict) else entries:
                    if not isinstance(entry, dict) or not {'offset', 'bytes', 'sha256'} <= entry.keys():
                        continue
                    stream.seek(entry['offset'])
                    body = stream.read(entry['bytes'])
                    if len(body) != entry['bytes'] or hashlib.sha256(body).hexdigest() != entry['sha256']:
                        raise ValueError(f'{key} 在 {entry["offset"]} 字节处的内容与清单不符')
                    count += 1
    # 有的本地包由脚本在运行中按名称索引，未列在上述 JSON 里。另存摘要，只比较前后内容。
    additional = {}
    for directory in ('ImagePacks2', 'SoundPacks'):
        for path in sorted((root / directory).rglob('*')):
            key = path.relative_to(root).as_posix()
            if path.is_file() and key not in packages:
                additional[key] = digest(path)
    for key in ['Script.pvf', 'audio.xml']:
        manifests[key] = digest(root / key)
    return {'manifests': manifests, 'packages': packages, 'entries': count, 'additional': additional}


def record(root, target):
    """保存本轮可复核的文件名及摘要，不复制任何包或脚本正文。"""
    result = snapshot(root)
    target.write_text(json.dumps(result, ensure_ascii=False, indent=2) + '\n')
    print(f'{target.name} 清单 {len(result["manifests"]) - 2}，包 {len(result["packages"])}，'
          f'带偏移条目 {result["entries"]}，包目录其余文件 {len(result["additional"])}', flush=True)
    return result


def verify(log, out):
    """每个子项都必须有通过记录。复用各项的帧尺寸、图层、方向和回收检查。"""
    AtRangerCut().assert_client(log, out / 'wide', out / 'touch')
    AtRangerTouch().assert_results(log, out / 'touch')
    for name in ['at_ranger_dance_audio', 'at_ranger_dance_render', 'at_ranger_sonic_widescreen']:
        if name + ' ... ok' not in log:
            raise AssertionError('未通过 ' + name)
    ReplayTest().assert_frames(out / 'sonic')
    for job, directory in [(5, 'dance-f'), (2, 'dance-m')]:
        RandomShoot().check_frames(out / directory, job)
    for folder in FRAMES.values():
        print(folder, len(list((out / folder).glob('*.png'))), 'PNG', flush=True)


def run():
    """现有二进制须指向其编译时装入的资源根目录，默认走本机离线 Cargo。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path)
    parser.add_argument('--resources', type=Path, default=ROOT / 'dnf-client')
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--threads', type=int, default=2)
    args = parser.parse_args()
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ, RUST_MIN_STACK='16777216')
    for name, directory in FRAMES.items():
        path = out / directory
        if path.exists() and any(path.iterdir()):
            raise FileExistsError(f'请使用新的回放目录，已有文件在 {path}')
        path.mkdir(exist_ok=True)
        env[name] = str(path)
    command = ([str(args.binary.resolve()), 'at_ranger'] if args.binary else
               ['cargo', 'test', '--locked', '--offline', '-p', 'dnf-client', '--lib', 'at_ranger', '--'])
    command.extend(['--nocapture', f'--test-threads={args.threads}'])
    before = record(args.resources, out / 'resources-before.json')
    log = out / 'client-tests.log'
    with log.open('x') as stream:
        result = subprocess.run(command, cwd=ROOT, env=env, stdout=stream, stderr=subprocess.STDOUT)
    after = record(args.resources, out / 'resources-after.json')
    if after != before:
        raise RuntimeError('回放期间游戏资源发生变化')
    text = log.read_text()
    print(text, flush=True)
    result.check_returncode()
    verify(text, out)


if __name__ == '__main__':
    run()
