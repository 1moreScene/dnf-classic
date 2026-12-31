"""额外的双端实战。仅按本席已观测的怪物位置操作按键，保留两端实际输入及报文。"""
import json
from pathlib import Path
import sys

from party import Peer, SUITE, session


class Approach:
    """各席按顺序接近一个存活目标。实际移动和怪物 AI 独立运行。"""

    def __init__(self, roles):
        """拿到技能距离和第二席开始寻敌时刻。"""
        self.roles = roles
        self.cast = [None] * len(roles)
        self.target = [None] * len(roles)

    def __call__(self, now, seat, row):
        """按实际脚底与朝向修正距离，投掷后再按住同一键。"""
        keys = dict.fromkeys(['ArrowUp','ArrowDown','ArrowLeft','ArrowRight','KeyQ'],False)
        role = self.roles[seat]
        if self.cast[seat] is not None:
            age = now - self.cast[seat]
            keys['KeyQ'] = any(lo <= age < hi for lo,hi in role['followup'])
            return keys
        if now < role['start']:
            return keys
        x, y, _ = row['position']
        mobs = [m for m in row['battle']['monsters'] if m['hp'] > 0 and m['hostile']]
        if not mobs:
            return keys
        target = next((m for m in mobs if m['identity']==self.target[seat]),None)
        if target is None:
            target = min(mobs, key=lambda m: abs(m['position'][0]-x)+abs(m['position'][1]-y))
            self.target[seat] = target['identity']
        tx,ty,_ = target['position']
        distance = x - tx
        if abs(ty-y)>7:
            keys['ArrowUp' if ty<y else 'ArrowDown']=True
        if distance > role['distance'] + 12:
            keys['ArrowLeft']=True
        elif distance < role['distance'] - 18:
            keys['ArrowRight']=True
        elif row['facing'] != 'Left':
            keys['ArrowLeft']=True
        elif abs(ty-y)<=7:
            keys['KeyQ']=True
            self.cast[seat]=now
        return keys


def main():
    """同一份建角资料，补测脚本另行保存，禁止写入确定性对照目录。"""
    source = json.loads((SUITE/'fixtures/party.json').read_text())
    moves = json.loads((SUITE/'contact/approach.json').read_text())
    for name, strategy in moves.items():
        if len(sys.argv)>2 and sys.argv[2]!=name:
            continue
        dest=Path(sys.argv[1]).resolve()/name
        session(dest, source[name], 12400, Approach(strategy))
        data=json.loads((dest/'session.json').read_bytes())
        for t,seat,seq,actor,op,body,raw,retry in data['packets']:
            if t>=0 and not retry and op in (Peer.USE,Peer.HIT,Peer.CREATE,Peer.DAMAGE,Peer.REMOVE,Peer.EFFECT):
                print(name,t,seat,Peer(op).name,body,flush=True)


if __name__ == '__main__':
    main()
