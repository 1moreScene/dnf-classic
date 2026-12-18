"""读取原 EXE、运行 Rust 离屏回放并保留逻辑画布。"""
from pathlib import Path
import os
import struct
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[1]


def bounds(frames, normal, hover):
    """逐像素比较两帧，返回所有变化的最小外接矩形，右下端点不计入。"""
    from test_ui_runtime import png
    width, height, rows = png(frames / (normal + '.png'))
    w, h, other = png(frames / (hover + '.png'))
    if (width, height) != (w, h) or (w, h) != (640, 480):
        raise ValueError((normal, hover))
    changed = [(x, y) for y, (a, b) in enumerate(zip(rows, other)) if a != b
               for x in range(width) if a[x*3:x*3+3] != b[x*3:x*3+3]]
    if not changed:
        raise ValueError(hover)
    xs, ys = zip(*changed)
    return min(xs), min(ys), max(xs) + 1, max(ys) + 1


def main():
    """每次建立独立输出目录，禁止覆盖旧回放或向真实频道发包。"""
    sys.path.insert(0, str(ROOT / 'tests'))
    env = os.environ.copy()
    env['PYTHONPATH'] = os.pathsep.join(str(ROOT / name) for name in ('tools', 'tests'))
    subprocess.run([sys.executable, '-B', '-m', 'unittest', '-v',
                    'test_common_skills.CommonSources'], cwd=ROOT, env=env, check=True)
    output = ROOT / 'artifacts'
    output.mkdir(exist_ok=True)
    frames = Path(tempfile.mkdtemp(prefix='windows-', dir=output))
    env['DNF_WINDOW_FRAMES'] = str(frames)
    print(frames, flush=True)
    subprocess.run(['cargo', 'test', '--offline', '-p', 'dnf-client', '--lib',
                    '--message-format', 'short', '--', 'common_skill',
                    'registered_npc_windows', 'casting_gauge', 'review_dialog'], cwd=ROOT, env=env, check=True)
    for name in ('guild-create', 'guild-intro', 'guild-page-2', 'guild-page-3',
                 'shop', 'visitor', 'compound-2', 'compound-4',
                 'progress-2', 'progress-4', 'quest-2701', 'quest-2702'):
        data = (frames / (name + '.png')).read_bytes()
        if struct.unpack_from('>II', data, 16) != (640, 480):
            raise ValueError(name)
    # 此处固定的是已复核的离屏测试帧范围。单像素越界也需要复查，不作为原版截图。
    for normal, hover, expected in [
            ('list-2701', 'hover-2701', (78, 171, 294, 192)),
            ('guild-members', 'guild-hover', (198, 159, 427, 177)),
            ('speaker-0', 'speaker-250', (549, 41, 640, 204)),
            ('speaker-250', 'speaker-500', (7, 0, 640, 204)),
            ('inline-half', 'inline-end', (240, 349, 585, 459)),
            ('guild-members', 'guild-menu', (203, 164, 303, 290)),
            ('work-0', 'work-100', (82, 256, 303, 337)),
            ('work-100', 'work-200', (81, 256, 303, 337)),
            ('booth', 'booth-hover', (254, 91, 386, 154)),
            ('expert-2', 'expert-hover-2', (79, 223, 295, 244)),
            ('expert-4', 'expert-hover-4', (79, 223, 295, 244))]:
        actual = bounds(frames, normal, hover)
        if actual != expected:
            raise ValueError((hover, actual, expected))
    # BC2181 的逐行首次匹配。半段与整段回放均只给第一次出现的词着色。
    from test_ui_runtime import png
    for name in ('inline-half', 'inline-end'):
        _, _, rows = png(frames / (name + '.png'))
        red = [x for row in rows[341:380] for x in range(189, 340)
               if row[3*x:3*x+3] == b'\xff\x00\x00']
        if not red or min(red) < 190 or max(red) >= 240:
            raise ValueError((name, red))
    # 逐编号核对六个阶段，防止别的任务的截图凑足总数。
    quests = {path.stem.split('-')[-1] for path in frames.glob('quest-*.png')}
    if len(quests) != 8:
        raise ValueError('副职业任务回放不完整')
    # 50325 的八个任务分别有 22 段委托和 18 段完成对白，首段委托单独以 dialog 命名。
    if len(list(frames.glob('depend-*.png'))) != 14 or len(list(frames.glob('complete-*.png'))) != 18:
        raise ValueError('委托或完成对白缺段')
    for quest in quests:
        for step in ('quest', 'dialog', 'list', 'hover', 'offer', 'solve'):
            path = frames / f'{step}-{quest}.png'
            if struct.unpack_from('>II', path.read_bytes(), 16) != (640, 480):
                raise ValueError(path)
        bounds(frames, f'dialog-{quest}', f'offer-{quest}')
        bounds(frames, f'offer-{quest}', f'solve-{quest}')


if __name__ == '__main__':
    main()
