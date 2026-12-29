"""用临时频道、角色和 Metal 窗口测量悲鸣洞穴第五图。客户端须以 --features probe 构建。"""
import argparse
from bisect import bisect_right
from contextlib import closing
import hashlib
import json
import math
import os
from pathlib import Path
import re
import select
import subprocess
import time

from benchmark_macos_tutorial import ROOT, characters, summarize
import mysql_database
from test_chat_input import key, text
from test_dungeon_battle import route, walk
from test_dungeon_session import DungeonSession, gate_events


def prepare(session, natural):
    """只在测试库开放王者级和入场任务。前四图通过频道指令清场，第五图不干预击杀。"""
    session.create()
    with closing(mysql_database.Session(session.root / 'characters.json')) as db, db:
        db.execute('UPDATE characters SET level=60')
        for quest in (4340, 428):
            db.execute('INSERT INTO character_completed_quests SELECT character_id,? FROM characters', (quest,))
        db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional) '
                   'SELECT character_id,0,105,4176,1 FROM characters')
        db.execute('INSERT INTO dungeon_permissions SELECT character_id,1501,3 FROM characters')
    events = gate_events() + [dict(type='click', control='worldmap-dungeon-3')]
    events += [dict(type='click', control='worldmap-next')] * 3
    events += [dict(type='click', control='worldmap-start'), dict(type='wait_server'),
               dict(type='pointer_leave'), dict(type='tick', milliseconds=1000),
               dict(type='wait_server'), dict(type='tick', milliseconds=2400)]
    for n in range(1, 5):
        events += [key(), text('//kill monster'), key(), key(), text(f'测试{n}'), key(),
                   dict(type='wait_status', chat_last=f'洛兰验证 : 测试{n}', chat_ready=True),
                   dict(type='tick', milliseconds=1000), dict(type='stream_inputs')]
    events.append(dict(type='stream_inputs'))
    if not natural:
        events.append(dict(type='probe_attacks', index=61147, slot=3))
    path = session.root / 'enter.json'
    path.write_text(json.dumps(events))
    return path


def enter(proc, steps):
    """用实际通行网格走过四个出口，释放输入后交给窗口墙钟。"""
    held = set()

    def send(payload):
        """每行只发送一次输入，空值结束本段回放。"""
        proc.stdin.write(json.dumps(payload) + '\n')
        proc.stdin.flush()

    def frame(ms, keys=(), grid=False):
        """输入超时或提前退出均判为失败，不能把城镇帧当作房间数据。"""
        nonlocal held
        send(dict(ms=ms, keys={k: k in keys for k in held.union(keys)}, passable=grid))
        held = set(keys)
        if not select.select([proc.stdout], [], [], 25)[0]:
            raise TimeoutError('等待角色回放超时')
        return json.loads(proc.stdout.readline())

    for index in range(6801, 6805):
        state = frame(20, grid=True)
        if state['map_index'] != index:
            raise RuntimeError(f'未进入 {index}')
        goal = state['gates'][0]['position'].copy()
        goal[0] += 50
        grid = state['passable']
        points = []
        for _ in range(410):
            battle = state['battle']
            if state['map_index'] == index + 1 and state['phase'] == 'Ready':
                break
            if (battle['moving'] or not battle['open'] or state['phase'] != 'Ready'
                    or state['map_index'] != index):
                time.sleep(.006)
                state = frame(100)
                continue
            x, y = state['position'][:2]
            # 第四图走墓碑上方，避开静态通行网格不含的物件碰撞。
            if index == 6804 and 350 < x < 750:
                state = frame(40, ['ArrowUp'] if y > 222 else ['ArrowLeft'])
                points.clear()
                continue
            if not points and x > 90:
                points = route(grid, (x, y), goal)
            while points and math.dist(points[-1], (x, y)) < 21:
                points.pop()
            tx, ty = points[-1] if points else goal
            state = frame(40, walk(tx-x, ty-y) if points else ['ArrowLeft'])
        else:
            raise RuntimeError(f'{index} 未通过出口，当前位置 {state["position"]}')
        frame(25)
        send(None)
    for _ in range(steps):
        frame(40, ['ArrowLeft'])
    state = frame(10)
    larvae = [m for m in state['battle']['monsters'] if m['index'] == 61147 and m['hp'] > 0]
    if state['map_index'] != 6805 or len(larvae) != 40:
        raise RuntimeError(f'起点不满足 6805 的 40 只活幼虫条件，实际 {len(larvae)}')
    send(None)
    return state['position']


def report(folder, args, position):
    """按实际呈现返回时间统计长帧，分开记录提交对应的更新帧和异步呈现间隔。"""
    data = json.loads((folder / 'frames.json').read_bytes())
    log = (folder / 'run.log').read_text()
    frames = data['frames']
    if (not data['completed'] or len(frames) != args.frames or 'IOSurface verified=' not in log
            or 'map/screamingcave/6805.map' not in log):
        raise RuntimeError('实际房间或 Metal 呈现校验失败')
    result = summarize(data, 0)
    result.update(position=position, frames=len(frames), natural=args.natural,
                  client_sha256=hashlib.sha256(args.client.read_bytes()).hexdigest())
    times = [0] + [f['elapsed_wall_ns'] for f in frames]
    intervals = [b-a for a, b in zip(times, times[1:])]
    if min(intervals) <= 0 or result['vsync']:
        raise RuntimeError('呈现时刻或垂直同步配置不符合要求')
    if not args.natural:
        begin = re.search(r'^probe_attack=61147,3,40,(\d+)$', log, re.M)
        spawn = re.search(r'^probe_spawn=61146,40,(\d+)$', log, re.M)
        if not begin or not spawn:
            raise RuntimeError('未观察到四十只同帧变身，请检查 probe 构建及窗口时长')
        elapsed = int(spawn[1]) - int(begin[1])
        # 窗口创建时重设 last_tick 并立即绘制，首帧沿用事件结束时的房间时钟。
        i = next((i for i, f in enumerate(frames)
                  if f['scene_elapsed_ms'] - frames[0]['scene_elapsed_ms'] == elapsed), None)
        if i is None or i == 0 or times[-1] - times[i+1] < 2_000_000_000:
            raise RuntimeError('未覆盖同帧生成及其后两秒，请增加 --frames')
        # 异步提交可能使最慢交付早于孵化帧序号。从前半秒到后一秒检查所有相邻交付。
        start = next(j for j, t in enumerate(times) if t >= times[i] - 500_000_000)
        end = next(j for j, t in enumerate(times) if t >= times[i+1] + 1_000_000_000)
        post_end = bisect_right(times, times[i+1] + 2_000_000_000) - 1
        result.update(spawn_ms=elapsed, frame_index=i, spawn_update_us=frames[i]['update_ns']/1000,
                      spawn_render_us=frames[i]['render_ns']/1000,
                      pre_update_us=max(f['update_ns'] for f in frames[start:i])/1000,
                      max_interval_us=max(intervals[start:end])/1000,
                      post_update_us=max(f['update_ns'] for f in frames[i+1:end])/1000,
                      post_2s_fps=(post_end - i - 1) / 2)
    (folder / 'summary.json').write_text(json.dumps(result, indent=2) + '\n')
    print(json.dumps(result))


def run(args):
    """显式使用测试 TLS、配置和日志目录，前台窗口结束后关闭本次频道。"""
    folder = args.output.resolve()
    folder.mkdir(parents=True)
    session = DungeonSession()
    session.setUp()
    try:
        path = prepare(session, args.natural)
        cmd = [args.client.resolve(), '--gpu', '--characters', '--account', 'test', '--server',
               f'{session.address[0]}:{session.address[1]}', '--events', path]
        env = {k: v for k, v in os.environ.items() if not k.startswith('DNF_')}
        env.update(DNF_DEV_TLS_DIR=str(characters.TLS_DIR), DNF_PASSWORD=characters.FIXTURE_PASSWORD,
                   DNF_CONFIG_DIR=str(session.root), DNF_RENDERER='metal',
                   DNF_FRAME_PROFILE=str(folder/'frames.json'), DNF_FRAME_PROFILE_FRAMES=str(args.frames),
                   DNF_FRAME_PROFILE_PNG=str(folder/'frame.png'))
        with (folder/'run.log').open('w') as log, subprocess.Popen(
                cmd, cwd=ROOT, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                stderr=log, text=True) as proc:
            try:
                position = enter(proc, args.steps)
                if proc.wait(timeout=90):
                    raise RuntimeError((folder/'run.log').read_text()[-800:])
            finally:
                if proc.poll() is None:
                    proc.kill()
    finally:
        session.tearDown()
    report(folder, args, position)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    parser.add_argument('--client', type=Path, default=Path(characters.CLIENT))
    parser.add_argument('--frames', type=int, default=12000)
    parser.add_argument('--steps', type=int, default=0, help='进入第五图后向左移动的 40 毫秒步数')
    parser.add_argument('--natural', action='store_true', help='保留自然 AI，不对齐变身起点')
    run(parser.parse_args())
