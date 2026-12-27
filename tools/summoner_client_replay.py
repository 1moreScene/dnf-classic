"""启动召唤师客户端离屏测试，核对双向关键帧、武器和桌面宽屏尺寸。"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / 'artifacts/summoner-client/frames'
WEAPONS = [33023, 33324, 33622, 33925, 34236]
ACTIONS = [21, 22, 23, 24, 25, 44, 45, 46, 47, 76, 77, 78, 79, 80, 82]
SUPPORT = {30: ['whistle'], 49: ['area', 'explosion'], 50: ['ball'], 81: ['area', 'release']}


def phases(skill):
    """根据受测技能的实际动作阶段决定必须比较的帧。"""
    if skill in SUPPORT:
        return [*SUPPORT[skill], 'end']
    stages = ['cast', 'start', 'circle']
    if skill == 82:
        stages += ['open', 'light', 'move', 'walk', 'exit', 'close']
        stages += [f'order{n}' for n in (*range(5), -1)]
    return [*stages, 'end']


def verify(output, full):
    """检验 PNG 尺寸、相邻阶段不能全部重用一帧，左右动作不能输出同一组图。"""
    summary = {}
    for skill in ACTIONS + list(SUPPORT):
        for weapon in WEAPONS if full or skill == 80 else [33622]:
            directions = []
            for right in [0, 1]:
                label = f'{skill}-{weapon}-{right}'
                frames = {}
                for phase in phases(skill):
                    file = output / f'{label}-{phase}.png'
                    data = file.read_bytes()
                    if data[:8] != b'\x89PNG\r\n\x1a\n' or struct.unpack_from('>2I', data, 16) != (854, 480):
                        raise ValueError(f'宽屏帧尺寸不符合要求 {file}')
                    frames[phase] = hashlib.sha256(data).hexdigest()
                if len(set(frames.values())) <= 1:
                    raise ValueError(f'不同阶段无画面变化 {label}')
                directions.append(frames)
                summary[label] = frames
            if directions[0] == directions[1]:
                raise ValueError(f'左右画面一致 {skill}-{weapon}')
    return summary


def main():
    """使用独立编译目录和单作业。仅核对已有图片时不重新执行 Cargo。"""
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument('--frames', type=Path, default=OUTPUT)
    args.add_argument('--verify-only', action='store_true')
    args.add_argument('--all-weapons', action='store_true')
    parsed = args.parse_args()
    output = parsed.frames.resolve()
    if not parsed.verify_only:
        # 保存画布时采用新建模式。保留上次回放，避免把旧结果混入本轮矩阵。
        if output.is_dir() and any(output.iterdir()):
            output = Path(tempfile.mkdtemp(dir=output.parent, prefix=f'{output.name}-'))
        print(f'本轮宽屏回放写入 {output}', flush=True)
        env = os.environ.copy()
        env.update(CARGO_TARGET_DIR='target/summoner-client', CARGO_PROFILE_TEST_DEBUG='0',
                   CARGO_PROFILE_DEV_DEBUG='0', RUST_MIN_STACK=str(16 << 20), DNF_SUMMONER_FRAMES=str(output))
        if parsed.all_weapons:
            env['DNF_SUMMONER_WEAPONS'] = '1'
        else:
            env.pop('DNF_SUMMONER_WEAPONS', None)
        subprocess.run(['cargo', 'test', '--config', 'profile.test.package.dnf-game.opt-level=0',
                        '--config', 'profile.test.package.dnf-client.opt-level=0',
                        '--locked', '--offline', '--jobs', '1', '-p', 'dnf-client',
                        '--lib', 'summoner', '--', '--test-threads=1', '--nocapture'],
                       env=env, cwd=ROOT, check=True)
    result = verify(output, parsed.all_weapons)
    print(f'核对 {len(result)} 组输入、{sum(map(len, result.values()))} 张 854×480 关键帧')
    (output / 'summoner-frames.json').write_text(json.dumps(result, indent=2) + '\n', encoding='utf8')


if __name__ == '__main__':
    main()
