"""换席验证女枪首次、续投、冷却拒绝、再次起手的晶块实扣。另查两端真实飞盘库存。"""
import argparse
from contextlib import closing
from pathlib import Path
from unittest.mock import patch

import phase6_live as live
import run
import party
import mysql_database

CASE = {
    'roles': [
        {'job': 3, 'growth': 1, 'skills': [[17,1],[171,1],[177,1]], 'press': []},
        {'job': 5, 'growth': 1, 'skills': [[51,1],[20,1],[72,5],[9,3],[171,1],[177,1]],
         'press': [[400,440],[2160,2200],[4040,4080],[9200,9240],[49000,49040]]}
    ],
    'disks': [1000, 7200],
    'duration': 53600
}
original = party.prepare


def prepare(room, roles):
    """只在临时账号登录前把两个角色的晶块改为五枚，各配备三枚飞盘。"""
    scripts=original(room,roles)
    with closing(mysql_database.Session(room.root/'characters.json')) as db,db:
        assert db.execute('UPDATE character_items SET additional=5 WHERE space=0 AND slot=74 AND item_id=3037').rowcount==2
        for uid,job in db.execute('SELECT character_id,job FROM characters ORDER BY character_id').fetchall():
            assert job in (3,5)
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) '
                       'VALUES(?,0,3,6001,3,0)', (uid,))
    return scripts


class InventoryKeys:
    """只向副本输入固定快捷键。连续投掷按键时间取第一组控制席的真实输入。"""

    def __init__(self, case, replay):
        """两个程序共用完全相同的输入，结束后逐帧对照。"""
        assert not replay
        self.case=case

    def keys(self, t, seat, row):
        """在冷却中多按一次，检查实际提交次数和最后一次起手的独立扣减。"""
        return {'Digit1':t==self.case['disks'][seat],
                'KeyQ':any(a<=t<b for a,b in self.case['roles'][seat]['press'])}


def main():
    """只复用采集、双端环境和只读库存查询，物品使用由客户端和服务端执行。"""
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('version', choices=live.BINS)
    parser.add_argument('dest', type=Path)
    args=parser.parse_args()
    dest=args.dest.resolve()
    dest.mkdir()
    exe=live.executables(args.version)
    inputs=run.manifest(run.ROOT,['tests/skill_architecture/phase6_live.py','tests/skill_architecture/phase6_stock.py',
        'tests/skill_architecture/drivers/*.py','tests/test_party_combat.py','tests/test_characters.py','tests/party_loss.py',
        'tests/mysql_database.py','tests/test_entry_review.py','tests/test_party.py','tests/test_at_spitfire_party.py',
        'tests/viewport.py','dnf-client/Script.pvf'])
    live.dump(dest/'stamp.json',dict(version=args.version,exe=exe,inputs=inputs,case=CASE))
    with patch.object(party,'prepare',prepare),patch.object(live,'Input',InventoryKeys):
        live.collect(dest,CASE,None)
    assert exe==live.executables(args.version)
    assert run.manifest(run.ROOT,inputs)==inputs
    live.dump(dest/'hashes.json',run.manifest(dest,['stamp.json','session.json','*.png']))
    print('saved',dest,flush=True)


if __name__=='__main__':
    main()
