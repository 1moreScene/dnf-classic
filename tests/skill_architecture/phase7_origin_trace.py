"""把真实提交、后台排队、UDP 序号、主线程快照和实际接收逐条连接。独立于原始比较器。"""
import json
from pathlib import Path
from collections import Counter
import phase7_origin as o
from phase7_control import run,phase7

read=run.compare.read
Q=o.Q
WALL='wall_aura'
G='corona_baekho'


def log(folder,case,seat,name='trace'):
    """按采集时的进程身份读取一席，不从 PID 大小推断先后。"""
    pid=read(folder/case/'session.json')['pids'][seat+1]
    return [line.split('\t',3 if name=='trace' else -1) for line in
        (folder/(case+'-inputs')/f'{name}-{pid}.tsv').read_text().splitlines()]


def select(rows,kind):
    """返回该类记录在原始线程日志中的位置。"""
    return [(i,int(us),int(step),data) for i,(us,step,k,data) in enumerate(rows) if k==kind]


def body(row):
    """忽略标记首列的线程时间或发送者，正文按字节核对。"""
    _,op,raw=row[3].split(' ',2)
    return int(op),bytes(json.loads(raw)).hex()


def skill(pair):
    """识别施放者、其被动物件及使用技能消息。保留完整创建包和物件注销。"""
    op,b=pair
    return op in (21,25) or (op in (5,23) and b[:4] in ('1101','00f0'))


def chain(tag,case):
    """联接一方的每条可靠职业消息。只有末帧中的子弹状态可能尚未发出或消费。"""
    d=Q/tag
    l,r=[log(d,case,i) for i in [0,1]]
    sent,pushed,queued=[select(l,k) for k in ('submit','broadcast','queued')]
    assert [body(t) for t in sent]==[body(t) for t in pushed]
    assert len(pushed)==len(queued)
    flush={int(b.split()[1]):(us,int(b.split()[0])) for i,us,s,b in select(l,'flush')}
    polls=select(l,'poll')
    for _,_,_,v in polls:
        now,prev,seq,ok=v.split()
        assert (int(now)-int(prev)>60)==(ok=='true')
    for rows in [l,r]:
        ends=select(rows,'end')
        assert [(s,v) for _,_,s,v in ends]==[(s,'Ready') for s in range(1,252)]
    def receive(kind):
        """从原日志选取与控制席提交匹配的消息。"""
        return [row for row in select(r,kind) if skill(body(row))]
    inbox,consumed,accepted=[receive(k) for k in ('inbox','consume','receive')]
    assert [body(v) for v in consumed]==[body(v) for v in accepted]
    scene=read(d/case/'session.json')
    wire=[(ms,q,op,b) for ms,s,q,_,op,b,_,retry in scene['packets']
          if s==0 and ms>=0 and not retry and skill((op,b))]
    result=[]
    for sub,worker,queue in zip(sent,pushed,queued,strict=True):
        op,b=body(sub)
        now,prev,q,opcode=map(int,queue[3].split())
        assert op==opcode and int(worker[3].split()[0])==now
        if not skill((op,b)):
            continue
        j=len(result)
        tick=(sub[2]-1)*40
        item=dict(ms=tick,op=op,body=b,submit_us=sub[1],worker_us=worker[1],queue_us=queue[1],
                  worker_ms=now,previous_ms=prev,seq=q)
        if q in flush:
            us,clock=flush[q]
            item.update(flush_us=us,flush_ms=clock)
            checks=[v for i,t,_,v in polls if t<=us and t>=queue[1] and int(v.split()[2])==q]
            assert checks and checks[-1].endswith(' true'),(tag,q,checks)
            item['polls']=checks
        if j<len(wire):
            assert (q,op,b)==wire[j][1:] and q in flush
            item['proxy_ms']=wire[j][0]
        if j<len(inbox):
            incoming=inbox[j]
            assert body(incoming)==(op,b)
            published=next(t for i,t,s,data in select(r,'publish') if i>incoming[0])
            item.update(inbox_us=incoming[1],publish_us=published)
        if j<len(consumed):
            consumer=consumed[j]
            assert body(consumer)==(op,b) and accepted[j][2]==consumer[2]
            snap=next(x for x in reversed(select(r,'snapshot')) if x[0]<consumer[0])
            assert snap[2]==consumer[2] and snap[1]<=consumer[1]
            decision=next(v for _,_,k,v in r[accepted[j][0]+1:] if k=='accepted')
            item.update(snapshot_us=snap[1],consume_us=consumer[1],consume_ms=(consumer[2]-1)*40,
                        accepted=decision=='true')
            if op==21 or case==G:
                assert item['accepted'],(tag,tick,item)
        else:
            assert case==G and tick==10000 and op==5 and b=='00f01200030000'
        result.append(item)
    assert len(consumed)<=len(inbox)<=len(wire)<=len(result)
    assert len(result)==(64 if case==G else 16),(case,len(result))
    creates=[(a['ms'],int.from_bytes(bytes.fromhex(a['body'])[11:13],'little')) for a in result if a['op']==21]
    if case==WALL:
        assert creates==[(1400,23021)]+[(1440,23022)]*5
        parent=next(a['body'][34:42] for a in result if a['op']==21)
        assert all(a['body'][2:10]==parent for a in result if a['op']==21 and a['ms']==1440)
    else:
        assert creates==[(1040,22247)]+[(t,22248) for t in range(1240,9641,600)]
        for i,a in enumerate(result):
            if a['op']==21 and a['ms']>=1240:
                prev=result[i-1]
                assert prev['ms']==a['ms'] and prev['op']==5 and prev['body']=='00f0010003010000'
        assert [a['ms'] for a in result if a['op']==23]==list(range(1880,9681,600))
    return result


def evidence():
    """将每个分歧的收包帧与可靠序号独立存盘。"""
    report={}
    for v in ['before','after']:
        for n in ['free','A2','B2','tail']:
            for case in ([G] if n=='tail' else [WALL,G]):
                tag=n+'-'+v
                report[tag+'/'+case]=chain(tag,case)
    for case in [WALL,G]:
        base=report['free-before/'+case]
        for key,rows in report.items():
            if not key.endswith('/'+case):
                continue
            assert [(x['ms'],x['op']) for x in rows]==[(x['ms'],x['op']) for x in base]
    return report


if __name__=='__main__':
    result=evidence()
    print(len(result),'条进程对照',sum(map(len,result.values())),'条提交')
