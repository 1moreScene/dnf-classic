"""使用隔离频道和真实窗口采样，保留逐帧提交、内存数据与固定时刻像素。"""
from __future__ import annotations

import argparse
import bisect
from collections import Counter
from contextlib import closing
import ctypes
import hashlib
import json
import os
from pathlib import Path
import platform
import statistics
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tests"))
import mysql_database
import test_characters as characters
from test_ui_runtime import png
from viewport import INSET, SIZE


def process_memory(pid):
    """统一读取 Windows 进程工作集与私有提交，不将游戏内部计数当作进程总量。"""
    if os.name != 'nt':
        return None
    from ctypes import wintypes

    class Counters(ctypes.Structure):
        """对应 Windows PROCESS_MEMORY_COUNTERS_EX2 的原字段顺序。"""
        _fields_ = [('cb', wintypes.DWORD), ('PageFaultCount', wintypes.DWORD)] + [
            (name, ctypes.c_size_t) for name in ('PeakWorkingSetSize', 'WorkingSetSize',
            'QuotaPeakPagedPoolUsage', 'QuotaPagedPoolUsage', 'QuotaPeakNonPagedPoolUsage',
            'QuotaNonPagedPoolUsage', 'PagefileUsage', 'PeakPagefileUsage', 'PrivateUsage',
            'PrivateWorkingSetSize')] + [('SharedCommitUsage', ctypes.c_ulonglong)]

    kernel = ctypes.WinDLL('kernel32', use_last_error=True)
    kernel.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
    kernel.OpenProcess.restype = wintypes.HANDLE
    kernel.CloseHandle.argtypes = [wintypes.HANDLE]
    handle = kernel.OpenProcess(0x1000 | 0x10, False, pid)
    if not handle:
        return None
    try:
        api = ctypes.WinDLL('psapi', use_last_error=True).GetProcessMemoryInfo
        api.argtypes = [wintypes.HANDLE, ctypes.POINTER(Counters), wintypes.DWORD]
        counters = Counters(cb=ctypes.sizeof(Counters))
        if not api(handle, ctypes.byref(counters), ctypes.sizeof(counters)):
            return None
        return dict(working_set_bytes=counters.WorkingSetSize,
                    private_commit_bytes=counters.PrivateUsage,
                    private_working_set_bytes=counters.PrivateWorkingSetSize,
                    peak_working_set_bytes=counters.PeakWorkingSetSize)
    finally:
        kernel.CloseHandle(handle)


def capture_process(command, env):
    """从进程创建采集到最后一帧，原始内存样本独立保存，采样不注入输入。"""
    started = time.monotonic()
    samples = []
    with subprocess.Popen(command, cwd=ROOT, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as process:
        try:
            while True:
                memory = process_memory(process.pid)
                if memory:
                    samples.append(dict(elapsed_seconds=time.monotonic() - started,
                                        unix_ns=time.time_ns(), **memory))
                try:
                    stdout, stderr = process.communicate(timeout=.05)
                    break
                except subprocess.TimeoutExpired:
                    if time.monotonic() - started > 120:
                        raise TimeoutError('performance capture exceeded 120 seconds')
        except BaseException:
            process.kill()
            process.communicate()
            raise
        return subprocess.CompletedProcess(command, process.returncode, stdout, stderr), samples


def summarize(report, warmup):
    """从实际提交时间差复算稳态吞吐与分阶段分布，启动和预热单独保留。"""
    frames = report['frames'][warmup:]
    elapsed = frames[-1]['elapsed_wall_ns'] - report['frames'][warmup - 1]['elapsed_wall_ns']
    result = dict(present_fps=len(frames) * 1e9 / elapsed, samples=len(frames))
    for key in ('update_ns', 'render_ns', 'present_ns', 'frame_work_ns'):
        values = sorted(frame[key] / 1000 for frame in frames)
        result[key.removesuffix('_ns') + '_us'] = dict(
            median=statistics.median(values), p95=values[int((len(values) - 1) * .95)],
            p99=values[int((len(values) - 1) * .99)])
    intervals = [right['elapsed_wall_ns'] - left['elapsed_wall_ns']
                 for left, right in zip(report['frames'][warmup-1:-1], frames)]
    intervals.sort()
    result['frame_interval_us'] = dict(median=statistics.median(intervals) / 1000,
        p95=intervals[int((len(intervals)-1)*.95)] / 1000,
        p99=intervals[int((len(intervals)-1)*.99)] / 1000)
    result['at_least_600_fps_fraction'] = sum(value <= 1e9 / 600 for value in intervals) / len(intervals)
    times = [frame['elapsed_wall_ns'] for frame in report['frames']]
    windows = [bisect.bisect_right(times, start + 1_000_000_000) - bisect.bisect_right(times, start)
               for start in range(times[warmup-1], times[-1] - 1_000_000_000, 100_000_000)]
    result['minimum_1s_present_fps'] = min(windows) if windows else None
    result['processors'] = dict(Counter(frame.get('processor') for frame in frames))
    result['item_info_frames'] = sum(bool(frame.get('item_info')) for frame in frames)
    result['skill_info_frames'] = sum(bool(frame.get('skill_info')) for frame in frames)
    return result


def add_memory_summary(result, report, memory, warmup):
    """只用实际预热结束至末次提交之间的样本汇总稳态，其余存活期峰值另存。"""
    if not memory:
        return
    first = report.get('first_start_unix_ns')
    steady = [sample for sample in memory if first and
              first + report['frames'][warmup-1]['elapsed_wall_ns'] <= sample['unix_ns'] <= first + report['elapsed_wall_ns']]
    if steady:
        result['steady_memory'] = {key: int(statistics.median(sample[key] for sample in steady))
            for key in ('working_set_bytes', 'private_commit_bytes', 'private_working_set_bytes')}
    result['peak_private_commit_bytes'] = max(sample['private_commit_bytes'] for sample in memory)


def meets_target(run):
    """窗口状态矩阵与登记地图扫描使用同一组门槛，失败数据不参与挑选或覆盖。"""
    return (run['present_fps'] >= 600 and run['minimum_1s_present_fps'] is not None
        and run['minimum_1s_present_fps'] >= 600 and run['frame_interval_us']['p95'] <= 1e6 / 600
        and run['steady_memory']['private_working_set_bytes'] < 200_000_000
        and run['steady_memory']['working_set_bytes'] < 200_000_000)


def main():
    """只操作本次测试的窗口、数据库和进程，不连接或关闭用户现有游戏会话。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--frames', type=int, default=3000)
    parser.add_argument('--warmup', type=int, default=100)
    parser.add_argument('--repeat', type=int, default=3)
    parser.add_argument('--compare', type=Path)
    scenarios = ['town', 'town-street', 'login', 'select', 'create', 'delete-dialog', 'worldmap', 'npc-dialog', 'inventory', 'item-hover', 'avatar-inventory',
                 'skills', 'personal', 'both-windows', 'game-settings', 'keyboard-settings', 'town-moving', 'dungeon', 'session'] + [f'hit-{job}' for job in range(6)]
    parser.add_argument('--scenario', choices=['all', *scenarios], default='town')
    parser.add_argument('--reference-pid', type=int)
    parser.add_argument('--visible', action='store_true')
    args = parser.parse_args()
    if not 0 < args.warmup < args.frames or args.repeat < 1:
        parser.error('require 0 < warmup < frames and repeat > 0')
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    if args.scenario == 'all':
        results = {}
        for scenario in scenarios:
            command = [sys.executable, '-X', 'utf8', str(Path(__file__).resolve()), '--output',
                str(args.output / scenario), '--scenario', scenario, '--frames', str(args.frames),
                '--warmup', str(args.warmup), '--repeat', str(args.repeat)]
            if args.visible:
                command.append('--visible')
            if args.reference_pid:
                command += ['--reference-pid', str(args.reference_pid)]
            run = subprocess.run(command, cwd=ROOT, capture_output=True, timeout=600)
            (args.output / f'{scenario}.log').write_bytes(run.stdout + run.stderr)
            if run.returncode:
                results[scenario] = dict(passed=False, error=run.stderr.decode('utf-8', errors='replace'))
            else:
                data = json.loads((args.output / scenario / 'summary.json').read_bytes())
                data['passed'] = all(meets_target(r) for r in data['runs'])
                results[scenario] = data
            print(json.dumps(dict(scenario=scenario, passed=results[scenario]['passed'],
                fps=results[scenario].get('median_present_fps'))), flush=True)
        summary = dict(passed=all(r['passed'] for r in results.values()), cases=results,
            acceptance=dict(minimum_1s_present_fps=600, p95_frame_interval_us=1e6 / 600,
                            max_private_working_set_bytes=200_000_000,
                            max_total_working_set_bytes=200_000_000))
        (args.output / 'summary.json').write_text(json.dumps(summary, indent=2) + '\n', encoding='utf-8')
        if not summary['passed']:
            raise SystemExit(1)
        return
    fixture = characters.CharacterTests()
    fixture.setUp()
    results = []
    try:
        if args.scenario in ('item-hover', 'avatar-inventory', 'session'):
            fixture.stop()
            fixture.start('--dev-seed-items')
        peer = fixture.peer()
        peer.roster()
        assert peer.create('帧率测试')[0] == b'\x01'
        peer.close()
        if args.scenario == 'item-hover':
            # 仅修改本次隔离数据库，使用已有说明回归验证过的真实装备及有效耐久。
            with closing(mysql_database.Session(fixture.root / 'characters.json')) as database:
                with database:
                    database.execute('INSERT INTO character_items(character_id,space,slot,item_id,durability) '
                        'SELECT character_id,0,9,11307,40 FROM characters')
        commands = [dict(type='wait_server'), dict(type='key', key='Enter'),
                    dict(type='wait_server'), dict(type='pointer', x=590+INSET, y=10)]
        if args.scenario == 'login':
            commands = []
        elif args.scenario == 'select':
            commands = commands[:1]
        elif args.scenario == 'create':
            commands = commands[:1] + [dict(type='click', control='create-character')]
        elif args.scenario == 'delete-dialog':
            commands = commands[:1] + [dict(type='click', control='delete-character')]
        elif args.scenario == 'worldmap':
            from test_dungeon_session import gate_events
            commands=gate_events()
        elif args.scenario in ('town-street','npc-dialog'):
            from test_town_presence import enter_street
            commands += enter_street()
            route=[('ArrowDown',600)]
            if args.scenario=='npc-dialog':
                route.append(('ArrowLeft',3460))
            for key,ms in route:
                commands += [dict(type='key_state',key=key,down=True),dict(type='tick',milliseconds=ms),
                    dict(type='key_state',key=key,down=False),dict(type='wait_server')]
            if args.scenario=='npc-dialog':
                commands += [dict(type='tick',milliseconds=90),dict(type='key',key='Space')]
        elif args.scenario in ('inventory', 'personal'):
            commands += [dict(type='key', key=dict(inventory='I', personal='M')[args.scenario])]
        elif args.scenario in ('game-settings', 'keyboard-settings'):
            page = args.scenario.split('-')[0]
            commands += [dict(type='key', key='Escape'), dict(type='click', control='system:' + page),
                         dict(type='pointer', x=590+INSET, y=10)]
        elif args.scenario == 'skills':
            commands += [dict(type='pointer', x=420, y=451)]
        elif args.scenario == 'town-moving':
            commands += [dict(type='key_state', key='ArrowLeft', down=True)]
        elif args.scenario in ('dungeon', 'session'):
            from test_dungeon_session import gate_events
            if args.scenario == 'session':
                commands += [dict(type='key', key='I'), dict(type='key', key='M'),
                    dict(type='key', key='Escape'), dict(type='key', key='I'),
                    dict(type='click', control='inventory:kind:1'), dict(type='key', key='Escape'),
                    dict(type='pointer', x=420, y=451),
                    dict(type='physical_key_state', key='F6', down=True),
                    dict(type='physical_key_state', key='F6', down=False), dict(type='pointer_leave')]
                commands += gate_events()[3:]
            else:
                commands = gate_events()
            commands += [dict(type='click', control='worldmap-dungeon-0'),
                dict(type='wait_server'), dict(type='tick', milliseconds=1000),
                dict(type='wait_server'), dict(type='tick', milliseconds=2400),
                dict(type='physical_key_state', key='KeyX', down=True)]
        elif args.scenario.startswith('hit-'):
            commands = [dict(type='key_state', key='KeyX', down=True)]
        elif args.scenario == 'item-hover':
            commands += [dict(type='key', key='I'), dict(type='pointer', x=348, y=220)]
        elif args.scenario == 'avatar-inventory':
            commands += [dict(type='key', key='I'), dict(type='click', control='inventory:kind:1')]
        elif args.scenario == 'both-windows':
            commands += [dict(type='key', key='I'), dict(type='key', key='M')]
        events = args.output / 'town.events.json'
        events.write_text(json.dumps(commands), encoding='utf-8')
        command = [str(characters.CLIENT), '--characters', '--account', 'test', '--server',
                   f'{fixture.address[0]}:{fixture.address[1]}', '--events', str(events)]
        if args.scenario.startswith('hit-'):
            command = [str(characters.CLIENT), '--hit-test', '--deterministic', '--job',
                       args.scenario.split('-')[1], '--events', str(events)]
        elif args.scenario == 'login':
            command = [str(characters.CLIENT), '--characters', '--server',
                       f'{fixture.address[0]}:{fixture.address[1]}', '--events', str(events)]
        env = dict(os.environ, DNF_PASSWORD=characters.FIXTURE_PASSWORD)
        for index in range(args.repeat):
            profile = args.output / f'window-{index}.json'
            run, memory = capture_process([*command, *([] if args.visible else ['--window-smoke'])], env=dict(env,
                DNF_FRAME_PROFILE=str(profile), DNF_FRAME_PROFILE_FRAMES=str(args.frames)))
            (args.output / f'window-{index}.memory.json').write_text(json.dumps(memory), encoding='utf-8')
            (args.output / f'window-{index}.log').write_bytes(run.stdout + run.stderr)
            if run.returncode:
                raise RuntimeError(run.stderr.decode('utf-8', errors='replace'))
            report = json.loads(profile.read_bytes())
            assert report['completed'] and report['presented_frames'] == args.frames
            assert all(tuple(frame['surface']) == SIZE and frame['controls'] > 0
                       for frame in report['frames'])
            results.append(summarize(report, args.warmup))
            add_memory_summary(results[-1], report, memory, args.warmup)
            print(json.dumps(results[-1]), flush=True)
        # 固定游戏时刻的离屏回放使用相同更新与绘制入口，供优化前后逐像素比较。
        fixed = commands + [dict(type='tick', milliseconds=500)]
        events.write_text(json.dumps(fixed), encoding='utf-8')
        snapshot = args.output / 'town.png'
        run = subprocess.run([*command, '--screenshot', str(snapshot)], cwd=ROOT, env=env,
                             capture_output=True, timeout=120)
        (args.output / 'town.log').write_bytes(run.stderr)
        if run.returncode:
            raise RuntimeError(run.stderr.decode('utf-8', errors='replace'))
        (args.output / 'town.json').write_bytes(run.stdout)
        state=json.loads(run.stdout)
        if args.scenario=='town-street':
            assert state['town']['entry']['area']==0, 'expected the actual town street'
        elif args.scenario=='worldmap':
            assert state.get('worldmap') and 'worldmap-dungeon-0' in state['control_names'], 'expected actual dungeon selection'
        elif args.scenario=='npc-dialog':
            assert state['game_ui'].get('npc_dialog') and 'npc-dialog:body' in state['control_names'], 'expected actual NPC dialog'
        elif args.scenario=='delete-dialog':
            assert state['flow']['modal']['type']=='delete', 'expected actual character deletion confirmation'
        elif args.scenario in ('game-settings', 'keyboard-settings'):
            options = state['game_ui']['options']
            assert options['page'] == page.title() and 'option:save' in state['control_names']
            assert options['draft']['game'][19] == 1, 'expected vertical synchronization off by default'
        if args.scenario == 'item-hover':
            assert json.loads(run.stdout)['ui'].get('item_info'), 'expected an actual item tooltip'
            assert all(r['item_info_frames'] > 0 for r in results), 'item tooltip was not rendered in the actual window'
        if args.scenario == 'skills':
            assert json.loads(run.stdout)['ui'].get('skill_info'), 'expected an actual skill tooltip'
            assert all(r['skill_info_frames'] > 0 for r in results), 'skill tooltip was not rendered in the actual window'
        width, height, rows = png(snapshot)
        assert (width, height) == SIZE, (width, height)
        output = dict(metric='successful_window_present_calls_per_wall_second',
                      scenario=args.scenario,
                      surface=[width, height], hidden_window=not args.visible, display_scanout_measured=False,
                      platform=platform.platform(),
                      client_sha256=hashlib.sha256(characters.CLIENT.read_bytes()).hexdigest(),
                      warmup=args.warmup, runs=results,
                      median_present_fps=statistics.median(r['present_fps'] for r in results),
                      pixel_sha256=hashlib.sha256(b''.join(rows)).hexdigest())
        if args.reference_pid:
            output['reference_process_memory'] = process_memory(args.reference_pid)
        if args.compare:
            before = json.loads(args.compare.read_bytes())
            assert tuple(before['surface']) == SIZE, "参考画面必须使用相同的桌面宽屏尺寸"
            output['pixels_identical'] = output['pixel_sha256'] == before['pixel_sha256']
            output['present_speedup'] = output['median_present_fps'] / before['median_present_fps']
            assert output['pixels_identical'], 'fixed-time town pixels changed'
        (args.output / 'summary.json').write_text(json.dumps(output, indent=2) + '\n', encoding='utf-8')
        print(json.dumps(output), flush=True)
    finally:
        fixture.tearDown()


if __name__ == '__main__':
    main()
