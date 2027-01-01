"""仅启动本机隔离服的 50 人洛兰负载测量。直接复用项目协议、账号和选角测试夹具。"""
import sys, os, time, json, threading, struct, socket, hashlib, math
from pathlib import Path
from contextlib import closing, contextmanager
from concurrent.futures import ThreadPoolExecutor
from collections import defaultdict
root = Path(__file__).resolve().parents[1]
out = root / 'artifacts' / ('mysql-bench-'+time.strftime('%Y%m%d-%H%M%S'))

sys.path[:0] = [str(root/'tests'),str(root/'tools')]
import test_party as party
import test_characters as chars
import mysql_fixture as fixture

now = time.perf_counter
pack = struct.pack
local = threading.local()
connect = socket.create_connection
ncores = os.cpu_count() or 1
events = defaultdict(list)

def loopback(addr, timeout=5):
    """使用五组本机回环测试客户端，连接目标限定为夹具分配的临时监听端口。"""
    assert addr == t.address and addr[0]=='127.0.0.1'
    sock = connect(addr,timeout,source_address=(local.host,0))
    sock.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
    return sock

def credentials(i):
    """只使用临时账号和本次进程内随机口令。"""
    local.host = '127.0.0.'+str(2+i%5)
    account = 'test' if i==0 else 'lortest'+str(i)
    return bytes(2)+chars.wire_string(account)+chars.wire_string(chars.FIXTURE_PASSWORD)

def register(i):
    """注册临时账号，首个账号已由协议夹具建立。"""
    if i:
        body=credentials(i)
        with closing(t.peer(False)) as r:
            r.send(0)
            r.send(65535,body)
            assert r.receive()==(1,65535,b'\1')

def authenticate(i):
    """只做 TLS、频道握手和登录，收到登录成功即结束计时。"""
    start=now()
    body=credentials(i)
    p=t.peer(False)
    p.sock.settimeout(float(os.environ.get('DNF_TEST_PEER_TIMEOUT', '20')))
    p.send(0)
    p.send(1,body)
    assert p.receive()[2][0]==1
    events['authenticate'].append(now()-start)
    return p

def login(i):
    """在临时测试服正常注册、登录、建角、进入私人房间。"""
    name = '洛兰'+ '甲乙丙丁戊'[i//10]+'一二三四五六七八九十'[i%10]
    register(i)
    p=authenticate(i)
    p.roster()
    result=p.create(name)[0]
    assert result==b'\1',(name,result)
    t.select(p,0)
    p.name=name
    return p

def receive(p,op,kind=0):
    """在多人同频道广播中等待指定消息，任何意外命令回执直接报错。"""
    while True:
        k,o,b=p.receive()
        if (k,o)==(kind,op):
            return b
        if k!=0 or o in (28,29,30,31,34,35,37,38,39,127):
            raise AssertionError((p.name,'expected',kind,op,'got',k,o,b[:16]))

def command(p,op,body=b'',expected=b'\1'):
    """校验请求和应答。"""
    p.send(op,body)
    result=receive(p,op,1)
    assert result==expected,(p.name,op,result)

def gate(p):
    """通过两道门进入洛兰入口，保留真实位置上报。"""
    for x,y,d,a,dx,dy in [(474,326,2,0,785,158),(1554,261,6,2,8,247)]:
        p.send(37,party.position(x,y,d))
        command(p,38,pack('<BBHHB',1,a,dx,dy,5),bytes(2))
        receive(p,24)
    p.send(37,party.position(650,241,6))

def form(group):
    """通过邀请和确认建立队伍。"""
    h=group[0]
    for p in group[1:]:
        command(h,10,pack('<HBI',p.actor,0,7))
        assert receive(p,7)[:2]==pack('<H',h.actor)
        command(p,11,pack('<HBI',h.actor,0,0),pack('<BHB',1,h.actor,0))
        assert receive(h,8)[:2]==pack('<H',p.actor)

def ready(group):
    """所有成员提交加载信息，并确认各自收到开战通知。"""
    for p in group:
        p.send(40,mask)
    for p in group:
        assert receive(p,30)==b''

def enter(group):
    """同时选图并加载首房，检查各席地图一致。"""
    start=now()
    h=group[0]
    command(h,15)
    for p in group:
        receive(p,27)
    command(h,16,pack('<HBB',1,0,0))
    maps=[(receive(p,28),receive(p,29)) for p in group]
    assert len(set(maps))==1
    ready(group)
    events['entry'].append(now()-start)
    return maps[0]

def fight(args):
    """根据各实例实际生成的地图和怪物完成战斗，统一节奏，错开各队操作。"""
    index,group,(info,room),begin,duration=args
    leader=group[0]
    boss=tuple(info[4:6])
    route=([(0,0)] if room[0] else [])+[(0,1),(0,2)]+([boss] if boss[0] else [])
    count=len(route)+1
    for n in range(count):
        rows=list(struct.iter_unpack('<HBHHBBBB',room[11:11+11*room[10]]))
        assert rows
        for j,row in enumerate(rows):
            target=begin+duration*(n+(j+0.15+0.65*(index+1)/len(groups))/len(rows))/count
            time.sleep(max(0,target-now()))
            start=now()
            leader.send(42,pack('<HH25x',row[2],group[j%len(group)].actor))
            for p in group:
                died=receive(p,38)
                assert died[:2]==pack('<H',row[2])
                receive(p,37)
            events['kill'].append(now()-start)
            if tuple(room[:2])==boss:
                for i in range(died[2]):
                    drop,item,amount=struct.unpack_from('<HII',died,3+17*i)
                    if item==0:
                        start=now()
                        command(leader,46,pack('<H14x',drop))
                        for p in group:
                            receive(p,39)
                            receive(p,14)
                        events['gold'].append(now()-start)
        if tuple(room[:2])==boss:
            break
        dest=route[n]
        xy=(48,233) if dest[0]<room[0] else (1300,216) if dest[0]>room[0] else (560,348)
        start=now()
        leader.send(48,pack('<BBII28x',*dest,*xy))
        maps=[receive(p,29) for p in group]
        assert len(set(maps))==1 and tuple(maps[0][:2])==dest
        room=maps[0]
        ready(group)
        events['room'].append(now()-start)
    uid=next(r[2] for r in rows if r[5]==3)
    leader.send(127,pack('<HH',leader.actor,uid)+mask[4:])
    for p in group:
        receive(p,127)
        receive(p,31)

def finish(group):
    """领队提交评分，各席接收结算、翻牌并验证金币入账通知。"""
    start=now()
    group[0].send(49,pack('<16xHH8x',70,70))
    for p in group:
        receive(p,34)
        receive(p,37)
        receive(p,5)
        receive(p,35)
    events['settle'].append(now()-start)
    for op in [72,73]:
        for p in group:
            p.send(op)
        for p in group:
            assert receive(p,op,1)[0]==1
    for seat,p in enumerate(group):
        p.send(74,bytes([0,seat]))
        for q in group:
            assert receive(q,74,1)[0]==1
        receive(p,14)

def snapshot():
    """仅采测试服 PID 的累计 CPU 时间、内存和进程 I/O。"""
    cpu=proc.cpu_times()
    mem=proc.memory_info()
    io=proc.io_counters()
    return dict(t=now(),cpu=cpu.user+cpu.system,rss=mem.rss,private=getattr(mem,'private',mem.rss),
                threads=proc.num_threads(),read=io.read_bytes,write=io.write_bytes,
                write_ops=io.write_count)

@contextmanager
def phase(name):
    """每 250 毫秒采样一次，平均 CPU 以阶段首尾进程时间差计算。"""
    stop=threading.Event()
    samples=[snapshot()]
    def sample():
        """后台记录服务端资源，不读写游戏数据库。"""
        while not stop.wait(.25):
            samples.append(snapshot())
    thread=threading.Thread(target=sample)
    thread.start()
    print('start',name,flush=True)
    try:
        yield
    finally:
        stop.set()
        thread.join()
    samples.append(snapshot())
    a,b=samples[0],samples[-1]
    secs=b['t']-a['t']
    one=(b['cpu']-a['cpu'])/secs
    peaks=[]
    for i,x in enumerate(samples):
        for y in samples[i+1:]:
            dt=y['t']-x['t']
            if dt>=1:
                peaks.append((y['cpu']-x['cpu'])/dt*100/ncores)
                break
    stat=dict(seconds=secs,cpu_pct=one*100/ncores,cores=one,
              peak_1s_pct=max(peaks,default=None),rss_peak_mib=max(s['rss'] for s in samples)/2**20,
              rss_end_mib=b['rss']/2**20,private_peak_mib=max(s['private'] for s in samples)/2**20,
              threads=b['threads'],read_mib_s=(b['read']-a['read'])/secs/2**20,
              write_mib_s=(b['write']-a['write'])/secs/2**20,write_ops_s=(b['write_ops']-a['write_ops'])/secs)
    report['phases'][name]=stat
    report['samples'][name]=samples
    print(name,{k:round(v,3) if isinstance(v,float) else v for k,v in stat.items()},flush=True)

def check_online(p):
    """要求每条连接都有自己的服务端应答。"""
    p.send(8,pack('<HB',p.actor,3))
    while True:
        data=receive(p,2)
        if data[0]==3:
            assert struct.unpack_from('<H',data,3)[0]==p.actor
            return

def measure_login(pool):
    """一个已进城角色持续查阅自身资料，另 49 个账号分阶段注册和登录。"""
    observer = login(0)
    with phase('register'):
        list(pool.map(register,range(1,50)))
    events.clear()
    with phase('authenticate'):
        users=[pool.submit(authenticate,i) for i in range(1,50)]
        while True:
            begin=now()
            check_online(observer)
            events['inspection'].append(now()-begin)
            if all(job.done() for job in users):
                break
            time.sleep(.01)
        assert len({job.result() for job in users})==49
    for key,times in events.items():
        values=sorted(t*1000 for t in times)
        report['durations_ms'][key]=values
        print(key,len(values),'p50/p95/max',*[round(values[math.ceil(len(values)*p)-1],2) for p in (.5,.95,1)])
    (out/'login.json').write_text(json.dumps(report,indent=2),encoding='utf8')

def measure(mode,seconds):
    """按顺序测空服、登录、城镇、进图、持续战斗和结算。"""
    import psutil
    global proc,mask,groups,t,report
    out.mkdir(parents=True,exist_ok=True)
    events.clear()
    os.environ['DNF_SERVER_METRICS']=str(out/(mode+'-metrics.json'))
    with fixture.isolated() as t:
        proc=psutil.Process(t.process.pid)
        report=dict(mode=mode,pid=proc.pid,logical=ncores,server_sha256=hashlib.sha256(chars.SERVER.read_bytes()).hexdigest(),
                    phases={},samples={},durations_ms={})
        machine=party.DungeonMachine()
        with phase('empty'):
            time.sleep(5)
        with ThreadPoolExecutor(max_workers=50) as pool:
            socket.create_connection=loopback
            try:
                if mode=='login':
                    with ThreadPoolExecutor(max_workers=5) as loader:
                        return measure_login(loader)
                with phase('login'),ThreadPoolExecutor(max_workers=5) as loader:
                    players=list(loader.map(login,range(50)))
            finally:
                socket.create_connection=connect
            assert len(set(p.actor for p in players))==50
            initial=fixture.loading_data(t,players[0].name)
            assert all(fixture.loading_data(t,p.name)==initial for p in players)
            mask=machine.loading(*initial,mask=0x5566)
            size=4 if mode=='party' else 1
            groups=[players[i:i+size] for i in range(0,50,size)]
            report['sizes']=list(map(len,groups))
            with phase('form_and_walk'):
                list(pool.map(form,groups))
                list(pool.map(gate,players))
                list(pool.map(check_online,players))
            with phase('town_idle'):
                time.sleep(8)
            with phase('enter'):
                maps=list(pool.map(enter,groups))
            with phase('combat'):
                begin=now()
                list(pool.map(fight,[(i,g,m,begin,seconds) for i,(g,m) in enumerate(zip(groups,maps))]))
            with phase('settle_cards'):
                list(pool.map(finish,groups))
            list(pool.map(check_online,players))
            with fixture.connect(t.config) as db,db.cursor() as cur:
                cur.execute('SELECT count(*),count(distinct account_id),sum(experience>0),sum(used_fatigue),sum(gold>0) FROM characters JOIN character_progress USING(character_id)')
                progress=tuple(map(int,cur.fetchone()))
                assert progress[:3]==(50,50,50) and progress[4]==50,progress
                report['verified']=dict(online=50,accounts=progress[1],with_exp=progress[2],fatigue=progress[3],with_gold=progress[4])
            for key,items in events.items():
                vals=sorted(x*1000 for x in items)
                report['durations_ms'][key]=vals
                print(key,len(vals),'p50/p95/max',*[round(vals[math.ceil(len(vals)*p)-1],2) for p in (.5,.95,1)])
            print('verified',report['verified'],flush=True)
            (out/(mode+'.json')).write_text(json.dumps(report,indent=2),encoding='utf8')
            time.sleep(1.2)

if __name__=='__main__':
    for mode in sys.argv[1:] or ['party','solo']:
        assert mode in ('party','solo','login')
        print('measuring',mode,flush=True)
        measure(mode,float(os.environ.get('DNF_BENCH_SECONDS',45)))
