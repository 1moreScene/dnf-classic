"""仅采样测试进程的 CPU 时间和 Windows GPU Engine 原始计数器。"""
import ctypes as c
import time
import os
import json
import threading
import subprocess
import statistics
import sys
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tests'))
sys.path.insert(0, str(ROOT / 'tools'))
pdh = c.WinDLL('pdh')
kernel = c.WinDLL('kernel32')
ptr = c.c_void_p
u32 = c.c_uint32
u64 = c.c_uint64


class Counter(c.Structure):
    """Windows PDH_RAW_COUNTER，FILETIME 由两个 DWORD 组成。"""
    _fields_ = [('status', u32), ('timestamp', u32 * 2), ('first', u64), ('second', u64), ('multi', u32)]


class Item(c.Structure):
    """PDH_RAW_COUNTER_ITEM_W 包含实例名及累计值。"""
    _fields_ = [('name', c.c_wchar_p), ('value', Counter)]


class Meter:
    """读取进程内核态、用户态累计时间和该 PID 各个 GPU 引擎的运行时间。"""
    def __init__(self, proc):
        """进程退出前按 PID 过滤本机引擎，避免把其他窗口的负载计入。"""
        self.proc = proc
        self.query, self.counter = ptr(), ptr()
        self.prefix = f'pid_{proc.pid}_'
        self.rows = []
        assert not pdh.PdhOpenQueryW(None, 0, c.byref(self.query))
        assert not pdh.PdhAddEnglishCounterW(self.query, r'\GPU Engine(*)\Running Time', 0, c.byref(self.counter))

    def sample(self):
        """Windows GPU Engine 的 Running Time 与进程时间都按百纳秒累计。"""
        a,b,k,u = u64(),u64(),u64(),u64()
        if not kernel.GetProcessTimes(ptr(int(self.proc._handle)), c.byref(a), c.byref(b), c.byref(k), c.byref(u)):
            raise c.WinError()
        stamp = time.time_ns()
        engines = {}
        if not pdh.PdhCollectQueryData(self.query):
            size,count = u32(),u32()
            pdh.PdhGetRawCounterArrayW(self.counter,c.byref(size),c.byref(count),None)
            if size.value:
                buf = c.create_string_buffer(size.value)
                if not pdh.PdhGetRawCounterArrayW(self.counter,c.byref(size),c.byref(count),buf):
                    for item in c.cast(buf, c.POINTER(Item))[:count.value]:
                        if item.name.startswith(self.prefix) and item.value.status <= 1:
                            engines[item.name[len(self.prefix):]] = item.value.first
        self.rows.append((stamp,(k.value+u.value)*100,engines,time.time_ns()-stamp))

    def monitor(self):
        """独立采样直到本次客户端正常结束。"""
        try:
            while self.proc.poll() is None:
                self.sample()
                time.sleep(.06)
        finally:
            pdh.PdhCloseQuery(self.query)


def summarize(profile, meter, warmup, mode, log):
    """按窗口提交间隔求分位数，硬件计数器仅使用完全处于采样段的点。"""
    data = json.loads(profile.read_bytes())
    assert data['completed'] and 'renderer=' + mode in log.lower(), log[-1000:]
    rows = data['frames']
    assert len(rows) > warmup + 100
    assert all(row['surface'] == [640, 480] for row in rows)
    start = data['first_start_unix_ns']
    begin = start + rows[warmup-1]['elapsed_wall_ns']
    end = start + rows[-1]['elapsed_wall_ns']
    marks = [v for v in meter.rows if begin <= v[0] and v[0]+v[3] < end]
    profile.with_suffix('.meter.json').write_text(json.dumps(marks), encoding='utf8')
    assert len(marks) >= 5, (len(marks), end-begin)
    t0,c0,g0,_ = marks[0]
    t1,c1,g1,_ = marks[-1]
    gpu = {k:round((g1[k]-g0[k])*100*100/(t1-t0),3) for k in g1.keys() & g0.keys()
           if g1[k] > g0[k]}
    if mode != 'software':
        assert gpu, '硬件进程没有可核对的 GPU Engine 计数器'
    samples = rows[warmup:]
    intervals = [b['elapsed_wall_ns']-a['elapsed_wall_ns']
                 for a,b in zip(rows[warmup-1:], samples)]
    ordered = sorted(intervals)
    cores = (c1-c0)/(t1-t0)
    cpu_ms = cores * statistics.mean(intervals) / 1e6
    result = dict(backend=mode, frames=len(intervals), warmup=warmup,
                  changed=sum(bool(r['draw_cache'][1]) for r in samples),
                  peak_commands=max(r['draw_cache'][0] for r in samples),
                  elapsed_ms=round((end-begin)/1e6, 2),
                  hz=round(len(samples)*1e9/(end-begin),1),
                  cpu_cores=round(cores,3), cpu_total_pct=round(100*cores/os.cpu_count(),2),
                  cpu_ms_per_frame=round(cpu_ms,4), gpu_engines_pct=gpu,
                  gpu_busiest_pct=max(gpu.values(),default=None), meter_count=len(marks),
                  utilization_ms=round((t1-t0)/1e6,2),
                  snapshots=(re.search(r'snapshots=(\d+)',log) or [None,None])[1],
                  **{f'p{p}':round(ordered[(p*len(ordered)-1)//100]/1e6,4) for p in (50,95,99)},
                  max_ms=round(ordered[-1]/1e6,4),
                  over_16ms=sum(t>1e9/60 for t in ordered),
                  **{k:round(statistics.mean(r[k+'_ns'] for r in samples)/1e6,4)
                     for k in ('render','present','update')})
    # 按完整提交间隔选最慢的 1%，避免把各阶段发生在不同帧的 P99 相加。
    if mode != 'software' and all('gpu' in r for r in samples):
        tail_count = (len(samples)+99)//100
        tail = sorted(range(len(samples)),key=intervals.__getitem__)[-tail_count:]
        result['gpu_copy_frames'] = sum(r['gpu']['copy'] for r in samples)
        result['overlap_frames'] = sum(r['gpu'].get('overlap',False) for r in samples)
        result['previous_wait_mean_ms'] = round(statistics.mean(
            r.get('previous_wait_ns',0) for r in samples)/1e6,5)
        result['vsync_frames'] = sum(r['gpu']['vsync'] for r in samples)
        result['processor_changes'] = sum(a['processor'] != b['processor']
                                          for a,b in zip(rows[warmup-1:],samples))
        for key in ('update','render','acquire','encode','submit','swap'):
            values = [(r if key in ('update','render') else r['gpu'])[key+'_ns'] for r in samples]
            result[f'{key}_mean_ms'] = round(statistics.mean(values)/1e6,5)
            result[f'{key}_tail_mean_ms'] = round(statistics.mean(values[i] for i in tail)/1e6,5)
    profile.with_suffix('.summary.json').write_text(json.dumps(result,indent=2), encoding='utf8')
    print(profile.stem, 'p50/p99',result['p50'],result['p99'],'CPU',result['cpu_total_pct'],
          'GPU',result['gpu_busiest_pct'],'CPU ms/frame',result['cpu_ms_per_frame'],flush=True)
    return result


def environment(profile, mode, n):
    """每次使用独立帧记录，禁用诊断回读及检查，严格指定后端。"""
    env = dict(os.environ, DNF_FRAME_PROFILE=str(profile), DNF_RENDERER=mode,
               DNF_FRAME_PROFILE_FRAMES=str(n))
    for key in ('DNF_FRAME_PROFILE_PNG','DNF_TEST_GPU','DNF_VERIFY_DRAW_CACHE','DNF_VERIFY_DX11_PRESENT',
                'DNF_TEST_AUTO_BACKEND','DNF_VERIFY_GPU_PROBE',
                'DNF_VERIFY_PRESENT_DAMAGE','DNF_DRAW_PROFILE','DNF_DISABLE_DRAW_CACHE'):
        env.pop(key,None)
    return env


def bench(exe, case, mode, profile, n, warmup):
    """运行独立 Rust 测试进程，生成战斗快照后进入正式隐藏窗口。"""
    env = environment(profile,mode,n)
    env['DNF_RENDER_BENCHMARK'] = case
    log = profile.with_suffix('.log')
    with log.open('wb') as f, subprocess.Popen([exe, 'render_workload','--ignored','--nocapture'],
            cwd=ROOT, env=env, stdout=f,stderr=subprocess.STDOUT) as proc:
        meter = Meter(proc)
        meter.monitor()
    text = log.read_text('utf8',errors='replace')
    assert proc.returncode == 0 and '1 passed' in text, text[-1500:]
    summarize(profile,meter,warmup,mode,text)



def multiplayer(profile, mode, pvp, n, warmup, session=None, party_map=None):
    """四个真实角色进入同一房间，首席切换到实时隐藏窗口，另三端持续发送按键。"""
    from contextlib import ExitStack, closing
    from test_options import click
    from test_party_combat import PartyCombat
    import test_characters as chars
    import sqlite3

    case = session or PartyCombat()
    if session is None:
        case.setUp()
    players = []
    logs = []
    sync = dict(type='wait_server')
    def wait(name):
        """通过已有 UI 等待命令定位可用按钮。"""
        return dict(type='wait_status',control=name)

    def tick(i, ms=40, **event):
        """让指定控制端实际推进并读取当前战斗对象。"""
        client = players[i]
        print(json.dumps(dict(ms=ms, **event)),file=client.stdin,flush=True)
        line = client.stdout.readline()
        if not line:
            raise RuntimeError(logs[i].read_text('utf8',errors='replace')[-1000:])
        return json.loads(line)

    try:
        if pvp:
            accounts = [case.player('演武'+name,False) for name in '甲乙丙丁']
            with closing(sqlite3.connect(case.root/'characters.sqlite')) as db, db:
                db.execute('UPDATE characters SET level=60')
            actions = [sync,dict(type='key',key='Enter'),sync,click('hud:navigation:2'),
                       click('contents:pvp'),wait('game-window:pvp:channel:51'),
                       click('game-window:pvp:channel:51'),wait('pvp:create')]
            host = actions+[click('pvp:create'),click('pvp:title'),dict(type='text',text='比武'),
                            click('pvp:confirm'),wait('pvp:map'),click('pvp:map'),
                            click('pvp:choice:1'),click('pvp:map-confirm')]
            guest = actions+[wait('pvp:join:1'),click('pvp:join:1'),click('pvp:accept'),
                             wait('pvp:ready'),click('pvp:ready')]
            tail = []
        else:
            accounts,host,guest = case.clients_at_gate(size=4)
            host += [click('worldmap-start'),sync]
            tail = [dict(type='wait_status',room=True),dict(type='tick',milliseconds=1000),
                    sync,dict(type='tick',milliseconds=2400)]
        with ExitStack() as stack:
            for i,account in enumerate(accounts):
                events = (host if not i else guest)+tail+[dict(type='stream_inputs')]
                path = case.root/f'events-{i}.json'
                path.write_text(json.dumps(events), encoding='utf8')
                log = profile.with_suffix(f'.{i}.log')
                logs.append(log)
                env = environment(profile,mode,n) if not i else os.environ.copy()
                env.update(DNF_PASSWORD=chars.FIXTURE_PASSWORD,DNF_CONFIG_DIR=str(case.root))
                command = [chars.CLIENT,'--characters','--account',account,'--server','%s:%d'%case.address,
                           '--events',path,'--inspect' if i else '--window-smoke']
                players.append(subprocess.Popen(command, cwd=ROOT,env=env,stdin=subprocess.PIPE,
                    stdout=subprocess.PIPE,stderr=stack.enter_context(log.open('w',encoding='utf8')),
                    text=True,encoding='utf8'))
                if pvp:
                    assert tick(i) is None
            for turn in range(230):
                states=[tick(i,click=[510,400]) if pvp and i==0 and turn%15==5 else tick(i)
                        for i in range(4)]
                if all(s and len(s['others'])==3 and
                       (s['pvp']['playing'] if pvp else s['phase']=='Ready') for s in states):
                    break
                time.sleep(.015)
            else:
                raise RuntimeError('四端未就绪 '+str([(s and s['phase'],s and len(s['others'])) for s in states]))
            assert len(set(s['map_index'] for s in states))==1
            if not pvp and party_map and states[0]['map_path'] != party_map:
                print('未进入指定地图，采样前重新组队', states[0]['map_path'], flush=True)
                return False
            # 仅通过方向键走到交战距离，避免两队相隔半张地图原地挥空。
            for turn in range(65):
                if pvp:
                    tx,ty=map(int,map(statistics.mean,zip(*(s['position'][:2] for s in states))))
                else:
                    x,y=states[0]['position'][:2]
                    targets=[m['position'] for m in states[0]['battle']['monsters'] if m['hp']>0]
                    if not targets:
                        break
                    tx,ty,_=min(targets,key=lambda p:abs(p[0]-x)+abs(p[1]-y))
                distances=[]
                for i,s in enumerate(states):
                    x,y=s['position'][:2]
                    distances.append((abs(tx-x),abs(ty-y)))
                    keys={'ArrowRight':tx-x>22,'ArrowLeft':x-tx>22,
                          'ArrowUp':y-ty>6,'ArrowDown':ty-y>6}
                    states[i]=tick(i,keys=keys)
                if all(dx<34 and dy<14 for dx,dy in distances):
                    break
                time.sleep(.008)
            start = dict(map=states[0]['map_path'],members=4,pvp=pvp,
                         positions=[s['position'] for s in states],monsters=len(states[0]['battle']['monsters']))
            profile.with_suffix('.room.json').write_text(json.dumps(start),encoding='utf8')
            print(profile.stem,start,flush=True)
            for i in range(4):
                tick(i,keys={'KeyX':True,'ArrowLeft':False,'ArrowRight':False,
                             'ArrowUp':False,'ArrowDown':False})
            client=players[0]
            meter=Meter(client)
            thread=threading.Thread(target=meter.monitor,daemon=True)
            thread.start()
            print('null',file=client.stdin,flush=True)
            start_tick=time.perf_counter()
            step=0
            active=0
            impacts=0
            hp=[s['hp'] for s in states]
            while client.poll() is None:
                assert time.perf_counter()-start_tick<60
                for i in range(1,4):
                    state=tick(i,ms=32,keys={'KeyX':step%12<6, 'KeyZ':step%35==5})
                    if state and len(state['others'])==3:
                        active+=1
                        hp[i]=min(hp[i],state['hp'])
                        impacts=max(impacts,state['battle']['impacts'])
                step+=1
                time.sleep(max(0,start_tick+step*.032-time.perf_counter()))
            thread.join(5)
            start.update(guest_ticks=step*3,connected_ticks=active,peak_impacts=impacts,
                         guest_hp_drop=[s['hp']-v for s,v in zip(states[1:],hp[1:])])
            profile.with_suffix('.room.json').write_text(json.dumps(start),encoding='utf8')
            assert active > step*2, start
            assert max(start['guest_hp_drop']) > 0 if pvp else impacts > 0, start
            log=logs[0].read_text('utf8',errors='replace')
            assert client.returncode==0,log[-900:]
            summarize(profile,meter,warmup,mode,log)
            return True
    finally:
        for client in players:
            if client.poll() is None:
                client.kill()
            client.wait(timeout=10)
            client.stdin.close()
            client.stdout.close()
        if session is None:
            case.tearDown()



DEFAULT_MODES = ('software','dx12','vulkan')
MODES = (*DEFAULT_MODES, 'dx11')
DEFAULT_CASES = ('crowd','79','81','85','party','pvp')
CASES = (*DEFAULT_CASES, 'thief')


def collect(folder):
    """保留每次结果以及同一场景各次统计量的中位数，防止仅挑选最快的一次。"""
    rows = []
    for path in sorted(folder.glob('*.summary.json')):
        case,trial,mode = path.name.split('.')[0].split('-')
        values=json.loads(path.read_bytes())
        assert values['backend']==mode
        rows.append(dict(case=case,trial=int(trial),**values))
    summary=[]
    for case in CASES:
        for mode in MODES:
            block = [r for r in rows if r['case']==case and r['backend']==mode]
            if not block:
                continue
            numeric = {field:statistics.median(r[field] for r in block)
                       for field in block[0] if field!='trial' and
                       all(isinstance(r[field],(float,int)) for r in block)}
            summary.append(dict(case=case,backend=mode,trials=len(block),**numeric,
                                misses=sum(r['over_16ms'] for r in block)))
    (folder/'summary.json').write_text(json.dumps(dict(results=summary,runs=rows),indent=2),encoding='utf8')
    return summary


def compare_vulkan_party(folder, trials, frames, warmup, party_map):
    """同一可执行文件交替使用同步与并行呈现，每次从日志及真实返回记录确认所走路径。"""
    original = os.environ.get('DNF_VK_SYNC')
    try:
        for trial in range(trials):
            for sync in (trial % 2 == 0, trial % 2 != 0):
                name = 'sync' if sync else 'overlap'
                os.environ['DNF_VK_SYNC'] = '1' if sync else '0'
                output = folder / name
                output.mkdir(exist_ok=True)
                path = output / f'party-{trial}-vulkan.json'
                print(f'Vulkan {name} {trial+1}/{trials}', flush=True)
                for _ in range(10):
                    if multiplayer(path,'vulkan',False,frames,warmup,party_map=party_map):
                        break
                else:
                    raise RuntimeError(f'未能进入指定组队地图 {party_map}')
                record = json.loads(path.with_suffix('.summary.json').read_bytes())
                assert record['frames'] == frames - warmup and not record['vsync_frames']
                assert record['overlap_frames'] == (0 if sync else frames - warmup - 1)
                collect(output)
    finally:
        if original is None:
            os.environ.pop('DNF_VK_SYNC', None)
        else:
            os.environ['DNF_VK_SYNC'] = original


def adaptive_summary(path):
    """按控制器的两段重载时间统计实际提交，保留首轮准备、重复试跑和切换首帧的开销。"""
    frames = json.loads(path.read_bytes())['frames']
    log = path.with_suffix('.log').read_text(encoding='utf8', errors='replace')
    assert '1 passed' in log and frames[-1]['elapsed_wall_ns'] >= 8_000_000_000, log[-1500:]
    assert 'GPU 绘制失败' not in log and '硬件离屏合成失败' not in log, log[-1500:]
    # 日志的 frame 是当时已成功提交的帧数。统计首轮准备的经过时间，期间窗口仍在绘制。
    first_probe = re.search(r'adaptive=init frame=(\d+).*?adaptive=measured frame=(\d+)', log, re.S)
    preparation = None
    if first_probe:
        start, end = map(int, first_probe.groups())
        preparation = dict(frames=end-start, elapsed_ms=round(
            (frames[end-1]['elapsed_wall_ns'] - frames[start-1]['elapsed_wall_ns']) / 1e6, 3))
    periods = [[], []]
    events = []
    last_ns, last_gpu = 0, False
    for i, frame in enumerate(frames):
        ns = frame['elapsed_wall_ns']
        interval = (ns - last_ns) / 1e6
        gpu = 'gpu' in frame
        if gpu != last_gpu:
            assert frame['draw_cache'][1] == 640*480 and frame['present_damage'] == [1, 640*480], i
            events.append(dict(frame=i, gpu=gpu, interval_ms=round(interval, 4)))
        if ns <= 2_000_000_000:
            periods[0].append((interval, gpu))
        elif 4_000_000_000 < ns <= 6_000_000_000:
            periods[1].append((interval, gpu))
        last_ns, last_gpu = ns, gpu
    samples = []
    for period in periods:
        times = sorted(ms for ms, _ in period)
        assert times, f'{path} 重载期间没有提交帧'
        samples.append(dict(fps=len(times)/2, gpu_frames=sum(g for _, g in period),
                            p99_ms=round(times[(len(times)*99-1)//100], 4),
                            max_ms=round(times[-1], 4),
                            over_16ms=sum(t > 1000/60 for t in times)))
    return dict(run=path.stem, init=log.count('adaptive=init '),
                first_preparation=preparation,
                measurements=log.count('adaptive=measured '),
                software_cached=log.count('adaptive=software_cached '),
                activations=log.count('adaptive=activate '),
                parked=log.count('adaptive=parked '),
                first=samples[0], repeat=samples[1], transitions=events)


def compare_adaptive(exe, folder, trials):
    """一轮内复用同一窗口，轮换固定软件与自动模式，保留计时、日志及末帧。"""
    results = []
    for trial in range(trials):
        for case in ('adaptive', 'adaptive_vignette'):
            reference = None
            modes = ('software', 'auto') if trial % 2 else ('auto', 'software')
            for mode in modes:
                path = folder / f'{case}-{trial}-{mode}.json'
                env = environment(path, mode, 80000)
                env.setdefault('DNF_BENCH_SHADOWS', '1')
                env.update(DNF_RENDER_BENCHMARK=case, DNF_FRAME_PROFILE_PNG=str(path.with_suffix('.png')))
                with path.with_suffix('.log').open('wb') as log:
                    subprocess.run([exe, 'render_workload', '--ignored', '--nocapture'],
                                   cwd=ROOT, env=env, stdout=log, stderr=subprocess.STDOUT,
                                   check=True, timeout=150)
                image = path.with_suffix('.png').read_bytes()
                assert reference is None or image == reference, f'{path} 恢复软件后的末帧不一致'
                reference = image
                row = adaptive_summary(path)
                print(row, flush=True)
                results.append(row)
                (folder/'summary.json').write_text(json.dumps(results, indent=2), encoding='utf8')


def main():
    """从锁定依赖构建测试和窗口，轮换后端次序以降低顺序偏差。"""
    import argparse
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output',type=Path)
    parser.add_argument('--cases',nargs='+',choices=CASES,default=DEFAULT_CASES)
    parser.add_argument('--backends',nargs='+',choices=MODES,default=DEFAULT_MODES,
                        help='只在选定的后端采样，例如 --backends software')
    parser.add_argument('--trials',type=int,default=3)
    parser.add_argument('--frames',type=int,default=4500)
    parser.add_argument('--warmup',type=int,default=500)
    parser.add_argument('--live-trials',type=int,help='联机单独设置轮数')
    parser.add_argument('--live-frames',type=int,help='联机每轮总帧数，包含预热')
    parser.add_argument('--party-map',help='仅采样指定组队地图，例如 map/lorien/s3.map')
    compare = parser.add_mutually_exclusive_group()
    compare.add_argument('--compare-adaptive',action='store_true',
                         help='分别用自动与软件模式测两段重载，每段两秒，间隔两秒静止')
    compare.add_argument('--compare-vulkan-party',action='store_true',
                        help='只测四人组队，同一构建交替比较同步及并行呈现')
    args=parser.parse_args()
    if args.compare_vulkan_party and (not args.party_map or args.warmup < 1):
        parser.error('Vulkan 组队对照需要 --party-map 和至少一帧预热')
    folder=args.output.resolve()
    folder.mkdir(parents=True,exist_ok=False)
    if args.compare_vulkan_party or (not args.compare_adaptive and any(case in args.cases for case in ('party','pvp'))):
        subprocess.run(['cargo','build','--locked','-p','dnf-client','-p','dnf-server'],cwd=ROOT,check=True)
    if args.compare_vulkan_party:
        compare_vulkan_party(folder, args.live_trials or args.trials, args.live_frames or args.frames,
                             args.warmup, args.party_map)
        return
    test=subprocess.check_output(['cargo','test','--locked','-p','dnf-client','--lib',
                                  '--no-run','--message-format=json'],cwd=ROOT)
    exe=next(row['executable'] for row in map(json.loads,test.splitlines()) if row.get('executable'))
    if args.compare_adaptive:
        compare_adaptive(exe, folder, args.trials)
        return
    live_trials = args.live_trials if args.live_trials is not None else args.trials
    for trial in range(max(args.trials,live_trials)):
        for case in args.cases:
            live = case in ('party','pvp')
            if trial >= (live_trials if live else args.trials):
                continue
            for i in range(len(args.backends)):
                mode=args.backends[(trial+i)%len(args.backends)]
                path=folder/f'{case}-{trial}-{mode}.json'
                if live:
                    for _ in range(10):
                        if multiplayer(path,mode,case=='pvp',args.live_frames or args.frames,
                                       args.warmup,party_map=args.party_map):
                            break
                    else:
                        raise RuntimeError(f'未能进入指定组队地图 {args.party_map}')
                else:
                    bench(exe,case,mode,path,args.frames,args.warmup)
                collect(folder)


if __name__=='__main__':
    main()
