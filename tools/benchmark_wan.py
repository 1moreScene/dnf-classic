"""仅在本地隔离服上用有序 TCP 中继复现往返延迟、抖动和慢读，保持真实 TLS。"""
import argparse
import asyncio
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import math
import os
import random
import socket
import struct
import threading
import time

import psutil
import benchmark_mysql as b
import test_pvp as pvp
from mysql_fixture import isolated, connect

clock = time.perf_counter
SLOW = {8, 9, 28, 29}
RTT = (60, 100, 140, 180)
RATE = 8192
pack = struct.pack


class Network:
    """中继按原字节顺序延迟转发，两端都在回环地址，不修改系统网络设置。"""
    def __init__(self, t, pause_seconds):
        """只接受测试夹具返回的动态监听端口。"""
        assert t.address[0] == '127.0.0.1' and t.address[1] != 18002
        self.address = t.address
        self.pause_seconds = pause_seconds
        self.loop = asyncio.new_event_loop()
        self.start = None
        self.active = set()
        self.errors = []
        self.paths = []
        self.counters = Counter()
        self.thread = threading.Thread(target=self.loop.run_forever, daemon=True)

    async def pump(self, i, source, target, downstream):
        """延迟按包到达时刻排队，避免把 RTT 重复叠加在每一小段 TCP 数据上。"""
        queue = asyncio.Queue(maxsize=32)
        rng = random.Random(5000 + i*2 + downstream)
        slow = i in SLOW and downstream

        async def consume():
            """延迟到期再写入，队列满时把读取压力传回源端。"""
            while True:
                due, data = await queue.get()
                if due > clock():
                    await asyncio.sleep(due-clock())
                target.write(data)
                await target.drain()

        writer = asyncio.create_task(consume())
        next_read = 0
        pause = 0
        try:
            while True:
                if slow and self.start:
                    if clock() >= pause:
                        pause = clock()+30
                        self.counters['pauses'] += 1
                        await asyncio.sleep(self.pause_seconds)
                    if next_read > clock():
                        await asyncio.sleep(next_read-clock())
                data = await source.read(1024 if slow else 16384)
                if not data:
                    return
                if writer.done():
                    await writer
                delay = 0
                if self.start:
                    delay = (260 if i in SLOW else RTT[i%4])/2000 * rng.uniform(.8, 1.2)
                    if slow:
                        next_read = clock()+len(data)/RATE
                    self.counters['down' if downstream else 'up'] += len(data)
                await queue.put((clock()+delay,data))
        finally:
            writer.cancel()
            await asyncio.gather(writer,return_exceptions=True)

    async def relay(self, i, reader, writer):
        """保持一人一条后端连接，测试账号和 IP 分组沿用本机 50 人夹具。"""
        current = asyncio.current_task()
        self.active.add(current)
        tasks = []
        remote = None
        try:
            src, remote = await asyncio.open_connection(*self.address,
                    local_addr=(f'127.0.0.{2+i%5}',0),limit=2048 if i in SLOW else 65536)
            if i in SLOW:
                remote.get_extra_info('socket').setsockopt(socket.SOL_SOCKET,socket.SO_RCVBUF,4096)
            tasks = [asyncio.create_task(self.pump(i,reader,remote,False)),
                     asyncio.create_task(self.pump(i,src,writer,True))]
            done, _ = await asyncio.wait(tasks,return_when=asyncio.FIRST_COMPLETED)
            for job in done:
                job.result()
            if self.start:
                self.errors.append((i,'EOF'))
        except Exception as e:
            if self.start:
                self.errors.append((i,str(e)))
        finally:
            for job in tasks:
                job.cancel()
            await asyncio.gather(*tasks,return_exceptions=True)
            writer.close()
            if remote:
                remote.close()
            self.active.discard(current)

    async def listen(self):
        """只在回环地址为每个席位分配一个测试转发端口。"""
        for i in range(50):
            self.paths.append(await asyncio.start_server(
                lambda r,w,index=i: self.relay(index,r,w), '127.0.0.1',0))

    async def shutdown(self):
        """停止接受新连接并回收全部转发任务。"""
        self.start = None
        for path in self.paths:
            path.close()
        tasks = list(self.active)
        for task in tasks:
            task.cancel()
        await asyncio.gather(*tasks,return_exceptions=True)
        for path in self.paths:
            await path.wait_closed()

    def __enter__(self):
        """建立独立事件循环，登录前暂不开启延迟。"""
        self.thread.start()
        asyncio.run_coroutine_threadsafe(self.listen(),self.loop).result(15)
        return self

    def __exit__(self,*args):
        """异常退出也关闭本次进程开启的所有监听。"""
        asyncio.run_coroutine_threadsafe(self.shutdown(),self.loop).result(10)
        self.loop.call_soon_threadsafe(self.loop.stop)
        self.thread.join()
        self.loop.close()


def clients(t,network):
    """正常认证建角，角色数量、频道和来源配额互相独立。"""
    b.t=t
    original=socket.create_connection
    def make(i):
        """临时库内首次创建后，分别切换到普通频道和决斗场。"""
        b.local.index=i
        p=b.authenticate(i)
        p.name='行者'+'甲乙丙丁戊'[i//10]+'一二三四五六七八九十'[i%10]
        p.index=i
        p.number=1 if i<20 else 10 if i<40 else 51 if i<46 else 52
        if p.number!=1:
            p.change_channel(p.number)
        p.roster()
        assert p.create(p.name)[0]==b'\1'
        t.select(p,0)
        if i>=40:
            pvp.until(p,0,48)
        return p
    def via_proxy(addr,timeout=5):
        """连接只允许指向本次随机分配的测试端口。"""
        assert addr==t.address
        path=network.paths[b.local.index].sockets[0].getsockname()
        s=original(path,timeout)
        s.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
        return s
    with ThreadPoolExecutor(max_workers=5) as pool:
        try:
            socket.create_connection=b.loopback
            list(pool.map(b.register,range(1,50)))
            socket.create_connection=via_proxy
            players=list(pool.map(make,range(50)))
        finally:
            socket.create_connection=original
    assert len({p.actor for p in players})==50
    return players


def setup(t,players):
    """给已选角的测试角色分配四个跨频道公会。建房、入座、公告、名单和结算均走正式协议。"""
    with connect(database=t.database) as db, db.cursor() as cur:
        for g in range(4):
            cur.execute('INSERT INTO guilds VALUES(%s,%s)',(g+1,'同盟'+'甲乙丙丁'[g]))
            cur.execute('INSERT INTO guild_state(guild_id,master) SELECT %s,character_id FROM characters WHERE name=%s',
                        (g+1,players[g].name))
            for p in players[g:40:4]:
                cur.execute('INSERT INTO guild_members SELECT character_id,%s,%s FROM characters WHERE name=%s',
                            (g+1,int(p.index==g),p.name))
        db.commit()
    def cross(p):
        """从私人房间穿过两道门，进入同频道公开街道。"""
        b.gate(p)
        b.check_online(p)
    with ThreadPoolExecutor(max_workers=10) as pool:
        list(pool.map(cross,players[:40]))
    for i in range(40,50,2):
        a,c=players[i:i+2]
        assert pvp.request(a,53,bytes([1,0,0,0,0]))==b'\1'
        room=1+(i-(40 if i<46 else 46))//2
        assert pvp.request(c,54,pack('<HB',room,0))==b'\1'+bytes(8)
    return players


def stats(samples):
    """最近秩分位数，毫秒。"""
    values=sorted(samples)
    return dict(count=len(values),**{name:round(values[math.ceil(q*len(values))-1]*1000,2)
             for name,q in [('p50',.5),('p95',.95),('p99',.99),('max',1)]})


def exercise(t,players,net,seconds,folder):
    """维持 40 人街道移动、公告和名单读取，另 5 间决斗房连续进行真实战绩结算。"""
    samples=defaultdict(list)
    start=clock()
    net.start=start
    deadline=start+seconds
    traffic=[Counter() for _ in players]
    actor_channel={p.actor:p.number for p in players}
    stop=threading.Event()
    proc=psutil.Process(t.process.pid)
    proc.cpu_percent()
    series=[]
    def watch(p,kind,op):
        """每次读取都核对移动广播的频道、公告归属和个人查询对象。"""
        while True:
            k,o,v=p.receive()
            if (k,o)==(0,22):
                actor=struct.unpack_from('<H',v)[0]
                assert actor_channel[actor]==p.number and actor!=p.actor,(p.index,actor)
                traffic[p.index]['moves_received']+=1
            if (k,o)==(0,153):
                # 153 只携带公告，正文写入会别和递增序号，逐条核验归属、顺序及重复投递。
                expected='同盟'+'甲乙丙丁'[p.index%4]+'集合'+str(traffic[p.index]['guild_notify']+1)
                assert v==b.chars.wire_string(expected),(p.index,v[:24])
                traffic[p.index]['guild_notify']+=1
            if (k,o)==(kind,op):
                if (kind,op)!=(0,2) or v[0]==3:
                    return v
            elif k==1:
                raise AssertionError((p.index,k,o,v[:8]))
    def street(p):
        """按节奏移动，穿插本人资料、两种公会名单和四名会长公告。"""
        i=p.index
        count=0
        group='slow' if i in SLOW else 'town'
        next_query=start+i*.01
        while not stop.is_set() and clock()<deadline:
            begin=clock()
            p.send(37,b.party.position(650+(count+i)%80,241,6))
            count+=1
            traffic[i]['moves_sent']+=1
            if begin>=next_query:
                p.send(8,pack('<HB',p.actor,3))
                answer=watch(p,0,2)
                assert struct.unpack_from('<H',answer,3)[0]==p.actor
                elapsed=clock()-begin
                samples[group].append(elapsed)
                if i not in SLOW:
                    samples['rtt_'+str(RTT[i%4])].append(elapsed)
                traffic[i]['probes']+=1
                next_query=begin+1
                if (traffic[i]['probes']+i)%5==1:
                    op=70 if traffic[i]['probes']%2 else 150
                    then=clock()
                    p.send(op)
                    body=watch(p,1,op)
                    assert body[0]==1 and struct.unpack_from('<I',body,1)[0]==i%4+1
                    samples[group+'_guild'].append(clock()-then)
                if i<4 and traffic[i]['probes']%6==1:
                    then=clock()
                    p.send(164,b.chars.wire_string('同盟'+'甲乙丙丁'[i]+'集合'+str(traffic[i]['writes']+1)))
                    assert watch(p,1,164)==b'\1'
                    samples['announcement'].append(clock()-then)
                    traffic[i]['writes']+=1
            stop.wait(max(0,begin+.25-clock()))
        p.send(8,pack('<HB',p.actor,3))
        assert struct.unpack_from('<H',watch(p,0,2),3)[0]==p.actor
    def duel(a,c):
        """保持同一房主，校验每一局的死亡、双方战绩、胜负与回房确认。"""
        i=a.index
        while not stop.is_set() and clock()<deadline:
            begin=clock()
            assert pvp.request(c,56,b'\1')==b'\1'
            assert pvp.request(a,209)==b'\1'
            for peer in (a,c):
                pvp.until(peer,0,45)
            then=clock()
            assert pvp.request(c,58,pack('<H',a.actor))==b'\1'
            n=traffic[i]['wins']+1
            for p,expect in [(a,(n,0)),(c,(0,n))]:
                assert pvp.until(p,0,46)==b'\1\0'
                assert struct.unpack_from('<II',pvp.until(p,0,48))==expect
                result=pvp.until(p,0,47)
                assert result[0]==0 and result[10]==2
            samples['duel_result'].append(clock()-then)
            assert pvp.request(c,60)==b'\1'
            assert pvp.request(a,60)==b'\1'
            traffic[i]['wins']+=1
            traffic[i+1]['losses']+=1
            stop.wait(max(0,begin- clock()+4))
    with ThreadPoolExecutor(max_workers=45) as pool:
        jobs=[pool.submit(street,p) for p in players[:40]]
        jobs.extend(pool.submit(duel,*players[i:i+2]) for i in range(40,50,2))
        try:
            while True:
                for job in jobs:
                    if job.done():
                        job.result()
                assert not net.errors,net.errors
                mem=proc.memory_info()
                sample=dict(elapsed=round(clock()-start,2),rss=round(mem.rss/2**20,2),
                            private=round(getattr(mem,'private',mem.rss)/2**20,2),
                            cpu=round(proc.cpu_percent()/(os.cpu_count() or 1),3),
                            threads=proc.num_threads(),connections=len(net.active),
                            probes=len(samples['town']),duels=len(samples['duel_result']))
                assert sample['connections']==50,sample
                series.append(sample)
                if len(series)%6==1:
                    print(sample,flush=True)
                with (folder/'samples.jsonl').open('a',encoding='utf8') as f:
                    f.write(json.dumps(sample)+'\n')
                if all(job.done() for job in jobs):
                    break
                time.sleep(min(5,max(.2,deadline-clock())))
        finally:
            stop.set()
    total=sum(traffic,Counter())
    assert total['wins']==total['losses']==len(samples['duel_result'])
    assert all(c['probes'] and c['moves_received'] and c['guild_notify'] for c in traffic[:40])
    # 全员停止产生公告与移动后再发送一次查询，确保各公会最后一次推送也已到达。
    def barrier(p):
        """以本人资料作为同一条 TLS 连接的最后一条回执。"""
        p.send(8,pack('<HB',p.actor,3))
        assert struct.unpack_from('<H',watch(p,0,2),3)[0]==p.actor
        assert traffic[p.index]['guild_notify']==traffic[p.index%4]['writes'],(p.index,traffic[p.index])
    with ThreadPoolExecutor(max_workers=40) as pool:
        list(pool.map(barrier,players[:40]))
    assert not net.errors and len(net.active)==50,net.errors
    total=sum(traffic,Counter())
    with connect(t.config) as db,db.cursor() as cur:
        cur.execute('SELECT COUNT(*),SUM(wins),SUM(losses) FROM pvp_record')
        assert tuple(map(int,cur.fetchone()))==(10,total['wins'],total['wins'])
        for table,n in (('characters',50),('guild_members',40),('guild_messages',4)):
            cur.execute(f'SELECT COUNT(*) FROM {table}')
            assert cur.fetchone()==(n,)
    # 存档校验完毕，再逐个确认离场写回，避免测试进程被回收时尚有未提交位置。
    def leave(p):
        """只在此次独立启动的测试服上退回选角。"""
        assert pvp.request(p,7)==bytes([1,0])
    with ThreadPoolExecutor(max_workers=25) as pool:
        list(pool.map(leave,players))
    assert not net.errors and len(net.active)==50,net.errors
    with connect(t.config) as db,db.cursor() as cur:
        cur.execute('SELECT COUNT(*) FROM character_area a JOIN characters c USING(character_id) WHERE a.y=241')
        assert cur.fetchone()==(40,)
        for p in players[:40]:
            cur.execute('SELECT x FROM character_area JOIN characters USING(character_id) WHERE name=%s',(p.name,))
            expected=650+(traffic[p.index]['moves_sent']-1+p.index)%80
            assert cur.fetchone()==(expected,),p.index
    report=dict(seconds=seconds,slow_clients=sorted(SLOW),pause_seconds=net.pause_seconds,
                normal_rtt_ms=RTT,slow_rtt_ms=260,limit_bytes_sec=RATE,logical=os.cpu_count(),
                server=hashlib.sha256(b.chars.SERVER.read_bytes()).hexdigest(),
                aggregate=total,net=net.counters,events={k:stats(v) for k,v in samples.items()},
                clients=traffic,errors=net.errors,measurements=series)
    (folder/'summary.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),encoding='utf8')
    (folder/'latencies.json').write_text(json.dumps(samples),encoding='utf8')
    print(report['events'],total,flush=True)


def main():
    """创建隔离库、临时监听和本机流量整形，默认连续运行十五分钟。"""
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--seconds',type=int,default=900)
    parser.add_argument('--pause-seconds',type=float,default=2,help='4 条慢连接每 30 秒暂停下行读取的秒数')
    args=parser.parse_args()
    if not __debug__:
        parser.error('验收依赖断言，请去掉 Python 的优化参数')
    if not 0 < args.pause_seconds <= 10:
        parser.error('暂停须大于 0 秒且不超过 10 秒，保留恢复窗口')
    if args.seconds<10:
        parser.error('需至少 10 秒以覆盖首个公告周期')
    folder=b.root/'artifacts'/('wan-'+time.strftime('%Y%m%d-%H%M%S'))
    folder.mkdir()
    print(folder,flush=True)
    os.environ['DNF_SERVER_METRICS']=str(folder/'metrics.json')
    with isolated() as t, Network(t,args.pause_seconds) as net:
        players=setup(t,clients(t,net))
        exercise(t,players,net,args.seconds,folder)


if __name__=='__main__':
    main()
