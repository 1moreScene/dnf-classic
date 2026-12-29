"""临时频道实测石巨人塔王者级领主房。用正常键盘事件靠近怪群，窗口按墙钟继续战斗。"""
import argparse
from bisect import bisect_right
from contextlib import closing
import json
import math
import os
from pathlib import Path
import statistics
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tests'))
import mysql_database
import test_characters as characters
from test_career_dungeons import route, script
from test_chat_input import key, text
from test_dungeon_battle import walk as steer
from test_dungeon_session import DungeonSession
from test_town_presence import enter_street, walk
from viewport import check_frame


def prepare(session):
    """西海岸出发，测试库只调整等级、所在城镇和难度权限。两条路线在领主之前均走七次出口。"""
    session.create()
    with closing(mysql_database.Session(session.root / 'characters.json')) as db, db:
        db.execute('UPDATE characters SET level=60')
        db.execute('INSERT INTO character_area SELECT character_id,3,2,474,234,5 FROM characters')
        db.execute('INSERT INTO dungeon_permissions SELECT character_id,13,3 FROM characters')
    wait = dict(type='wait_server')
    events = [wait, key(), wait] + enter_street()
    for direction, ms in [('Down', 500), ('Right', 10500), ('Right', 3400), ('Right', 3800)]:
        events += walk(direction, ms) + [dict(type='tick', milliseconds=2000)]
    events += [dict(type='click', control='worldmap-dungeon-2')] + [dict(type='click', control='worldmap-next')] * 3
    events += [dict(type='click', control='worldmap-start'), wait, dict(type='pointer_leave'),
               dict(type='tick', milliseconds=1000), wait, dict(type='tick', milliseconds=2400)]
    dungeon = script('dungeon', 13)
    start = tuple(map(int, dungeon['start map']))
    bosses = iter(map(int, dungeon['boss map']))
    paths = {boss: list(route(13, start, boss)) for boss in zip(bosses, bosses)}
    count, = {len(path) for path in paths.values()}
    for i in range(count):
        events += [key(), text('//kill monster'), key(), key(), text(f'测试{i}'), key(),
                   dict(type='wait_status', chat_last=f'洛兰验证 : 测试{i}', chat_ready=True),
                   dict(type='tick', milliseconds=1000), dict(type='stream_inputs')]
    events.append(dict(type='stream_inputs'))
    path = session.root / 'events.json'
    path.write_text(json.dumps(events), encoding='utf8')
    return path, paths


def enter(proc, paths):
    """按服务器给出的领主位置选路。遇到障碍时侧移和跳跃，不写入角色或怪物坐标。"""
    held = set()

    def frame(ms=30, keys=()):
        """回放只提交时间和按键，等待客户端返回当前房间。"""
        nonlocal held
        event = dict(ms=ms, keys={k: k in keys for k in held.union(keys)})
        print(json.dumps(event), file=proc.stdin, flush=True)
        held = set(keys)
        return json.loads(proc.stdout.readline())

    state = frame()
    for dest, _ in paths[tuple(state['boss'])]:
        gate = next(g for g in state['gates'] if g['destination'] == list(dest))
        tx, ty = gate['position']
        direction = gate['direction']
        tx += dict(Left=50, Right=-50).get(direction, 0)
        horizontal = direction in ('Left', 'Right')
        for j in range(950):
            if state['phase'] == 'Ready' and state['start']['position'] == list(dest):
                break
            if state['phase'] != 'Ready' or state['battle']['moving'] or not state['battle']['open']:
                time.sleep(.006)
                state = frame(100)
                continue
            x, y = state['position'][:2]
            distance = math.dist((x, y), (tx, ty))
            keys = ['Arrow' + direction]
            if horizontal and abs(tx-x) > 85:
                keys = steer(tx-x, 320-y)
            elif distance > 18 and j < 140:
                keys = steer(tx-x, ty-y)
            if j > 140:
                if j % 55 < 13:
                    sides = ('ArrowUp', 'ArrowDown') if horizontal else ('ArrowLeft', 'ArrowRight')
                    keys = [sides[(j // 55) % 2]]
                elif j % 55 < 31:
                    keys = ['Arrow' + direction]
                elif j % 55 < 48:
                    keys = steer(tx-x, ty-y)
            if j >= 140 and j % 25 == 0:
                keys.append('KeyC')
            state = frame(85 if distance > 50 else 32, keys)
        else:
            raise RuntimeError((state['map_index'], state['position'], gate))
        frame()
        print('null', file=proc.stdin, flush=True)
        state = frame()

    # 两张领主图中取距离普拉塔尼最近的铁锤石巨人，保留整房 AI、受击、阴影与发光附层。
    monsters = state['battle']['monsters']
    boss = next(m['position'] for m in monsters if m['index'] == 3001)
    target = min((m['position'] for m in monsters if m['index'] in (76, 78)),
                 key=lambda p: abs(p[0] - boss[0]))
    for j in range(220):
        x, y = state['position'][:2]
        if abs(x - target[0]) < 55 and abs(y - target[1]) < 20:
            break
        keys = steer(target[0]-x, target[1]-y)
        if j % 14 == 0:
            keys.append('KeyC')
        state = frame(82, keys)
    for j in range(74):
        state = frame(55, ['KeyX'] if j % 2 == 0 else [])
    state = frame()
    if state['phase'] != 'Ready' or state['start']['position'] != state['boss'] or state['hp'] <= 0:
        raise RuntimeError('未能在领主房进入战斗')
    print('null', file=proc.stdin, flush=True)
    return state


def run(args):
    """只控制本次创建的隐藏窗口，保存采样起点、尾帧及每次成功提交的分段耗时。"""
    folder = args.output.resolve()
    folder.mkdir(parents=True, exist_ok=False)
    profile = folder / 'frames.json'
    session = DungeonSession()
    session.setUp()
    try:
        path, paths = prepare(session)
        cmd = [args.client.resolve(), '--characters', '--account', 'test', '--server',
               '%s:%d' % session.address, '--events', path, '--window-smoke']
        env = dict(os.environ, DNF_PASSWORD=characters.FIXTURE_PASSWORD, DNF_CONFIG_DIR=str(session.root),
                   DNF_FRAME_PROFILE=str(profile), DNF_FRAME_PROFILE_FRAMES=str(args.frames),
                   DNF_FRAME_PROFILE_PNG=str(folder / 'frame.png'))
        with (folder / 'run.log').open('w') as log, subprocess.Popen(
                cmd, cwd=ROOT, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log,
                text=True, encoding='utf8', env=env) as proc:
            try:
                start = enter(proc, paths)
                (folder / 'start.json').write_text(json.dumps(start), encoding='utf8')
                if proc.wait(timeout=90):
                    raise RuntimeError('客户端失败，请查看 run.log')
            finally:
                if proc.poll() is None:
                    proc.kill()
    finally:
        session.tearDown()
    check_frame(folder / 'frame.png')
    data = json.loads(profile.read_bytes())
    rows = data['frames']
    log = (folder / 'run.log').read_text(encoding='utf8')
    if not data['completed'] or len(rows) != args.frames or start['map_path'] not in log:
        raise RuntimeError('领主房或提交帧数不匹配')
    # 只统计窗口已完整经过的一秒，避免把最后不满一秒的尾段当作掉帧。
    times = [r['elapsed_wall_ns'] for r in rows]
    windows = (i - bisect_right(times, t - 1_000_000_000)
               for i, t in enumerate(times, 1) if t >= 1_000_000_000)
    result = dict(map=start['map_index'], position=start['position'], frames=len(rows),
                  fps=round(data['present_fps']), minimum_1s_fps=min(windows, default=None),
                  verify='DNF_VERIFY_DRAW_CACHE' in env, draw_profile='DNF_DRAW_PROFILE' in env,
                  render_us=round(statistics.mean(r['render_ns'] for r in rows) / 1000),
                  update_us=round(statistics.mean(r['update_ns'] for r in rows) / 1000))
    (folder / 'summary.json').write_text(json.dumps(result), encoding='utf8')
    print(result)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    parser.add_argument('--client', type=Path, default=characters.CLIENT)
    parser.add_argument('--frames', type=int, default=4200)
    run(parser.parse_args())
