"""按实际控制者、物件身份与受体核对双端实战。只对同场两席断言最终生命，不强制不同地图的目标一致。"""
from enum import IntEnum
import json
from pathlib import Path
import struct
import sys

from compare import Domain, read
from party import Peer


class Stationary(IntEnum):
    """同版对象表中的独立拳与附着炸弹。"""
    GAEBOLG = 22228
    C4 = 22244


def health(row):
    """取本席所有怪物的组合身份和当前生命。"""
    return {struct.pack('<HH', *m['identity']): m['hp'] for m in row['battle']['monsters']}


def check(folder, pair):
    """追踪 13h、14h 的攻击者，允许由目标控制席提交最终伤害。"""
    log = read(folder/pair/'session.json')
    frames = log['frames']
    rows = frames[-1][1]
    hp = health(rows[0])
    assert hp == health(rows[1]), (pair, hp, health(rows[1]))
    packets = [(t, seat, op, bytes.fromhex(body)) for t,seat,_,_,op,body,_,retry in log['packets']
               if t >= 0 and not retry]
    result = []
    for seat in range(2):
        actor = rows[1-seat]['others'][0]['actor']
        owner = struct.pack('<HH', Domain.CHARACTER, actor)
        kind = Stationary.C4 if pair == 'c4' else (Stationary.GAEBOLG if seat else None)
        attacker = owner
        entry = dict(actor=actor, seat=seat, map=rows[seat]['map_index'])
        if kind:
            created = [b for t,s,op,b in packets if s==seat and op==Peer.CREATE and b[1:5]==owner
                       and struct.unpack_from('<H',b,11)[0]==kind]
            assert len(created)==1, (pair, seat, '缺少独立对象或发生重复创建',len(created))
            body = created[0]
            attacker = body[17:21]
            entry['creation'] = body.hex()
            assert any(kind in f[seat]['passive_objects'] and kind in f[1-seat]['others'][0]['passive_objects']
                       for _,f in frames), (pair,seat,'双端未同时看到物件')
            if kind == Stationary.C4:
                target = body[5:9]
                assert target != owner and target[2:]+target[:2] == body[33:37]
                assert any(op==Peer.HIT and b[:8]==owner+target and not b[22] for _,_,op,b in packets)
                assert any(op==Peer.REMOVE and b[:4]==attacker for _,_,op,b in packets)
                assert kind not in rows[seat]['passive_objects'] and kind not in rows[1-seat]['others'][0]['passive_objects']
        hits = [(t,s,b) for t,s,op,b in packets if op==Peer.HIT and b[:4]==attacker]
        applied = []
        for t,s,op,b in packets:
            if op != Peer.DAMAGE or b[:4] != attacker:
                continue
            assert any(h[:8]==b[:8] and not h[22] for _,_,h in hits), (t, b.hex())
            amount,loss,after = struct.unpack_from('<iii',b,22)
            if loss>0:
                applied.append(dict(time=t,controller=s,target=b[4:8].hex(),damage=amount,loss=loss,hp=after))
        assert applied, (pair,seat,'本次没有有效扣血')
        for item in applied:
            assert hp[bytes.fromhex(item['target'])] <= item['hp']
        if kind == Stationary.C4:
            assert any(i['target']==target.hex() for i in applied)
        entry.update(hits=len(hits),stuck=sum(b[22] for _,_,b in hits),damage=applied)
        result.append(entry)
    return result


def main():
    """为每个实际旧版或新版频道单独落盘，不丢弃偶发未命中。"""
    for path in map(Path,sys.argv[1:]):
        report={pair:check(path,pair) for pair in ('c4','upper_punch')}
        (path/'contact.json').write_text(json.dumps(report,indent=2))
        print(path, {k:[(x['hits'],len(x['damage'])) for x in v] for k,v in report.items()})


if __name__=='__main__':
    main()
