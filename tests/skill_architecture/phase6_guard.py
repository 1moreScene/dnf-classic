"""女枪仅有一枚晶块时尝试起手，随后走到法师前方，检验物件与受击怪物分属两席的实战。"""
import argparse
from contextlib import closing
from pathlib import Path
from unittest.mock import patch

import phase6_live as live
import run
import party
import mysql_database

CASE = {
    'roles': run.compare.read(live.SPEC)['return_contact']['roles'],
    'duration': 9000,
    'walk': [[480, 2480, 1200], [240, 3040, 1240]],
    'press': [[400, 440], [3040, 4600]]
}
original = party.prepare


def prepare(room, roles):
    """在登录前仅减少女枪主背包的晶块数，保留法师的独立堆栈。"""
    scripts = original(room, roles)
    with closing(mysql_database.Session(room.root / 'characters.json')) as db, db:
        assert db.execute('UPDATE character_items SET additional=1 WHERE space=0 AND slot=74 '
                          'AND item_id=3037 AND character_id IN '
                          '(SELECT character_id FROM characters WHERE job=5)').rowcount == 1
    return scripts


class FixedKeys:
    """由同一份固定按键控制两角色，不能指定怪物控制席或改写怪物位置。"""

    def __init__(self, case, replay):
        """每一版独立读取相同按键。"""
        assert not replay
        self.case = case

    def keys(self, t, seat, row):
        """保持首组光电鳗的蓄力区间。女枪按 Q 后才开始走动。"""
        a, b, up = self.case['walk'][seat]
        lo, hi = self.case['press'][seat]
        return dict(ArrowLeft=a <= t < b, ArrowUp=a <= t < up, KeyQ=lo <= t < hi)


def main():
    """复用已封存的进程校验和采集流程，独立登记输入与结束摘要。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('version', choices=live.BINS)
    parser.add_argument('dest', type=Path)
    args = parser.parse_args()
    dest = args.dest.resolve()
    dest.mkdir()
    exe = live.executables(args.version)
    inputs = run.manifest(run.ROOT, ['tests/skill_architecture/phase6_live.py',
        'tests/skill_architecture/phase6_guard.py', 'tests/skill_architecture/phase6/return_contact.json',
        'tests/skill_architecture/drivers/*.py', 'tests/test_party_combat.py', 'tests/test_characters.py',
        'tests/party_loss.py', 'tests/mysql_database.py', 'tests/test_entry_review.py', 'tests/test_party.py',
        'tests/test_at_spitfire_party.py', 'tests/viewport.py', 'dnf-client/Script.pvf'])
    live.dump(dest / 'stamp.json', dict(version=args.version, exe=exe, inputs=inputs, case=CASE))
    with patch.object(party, 'prepare', prepare), patch.object(live, 'Input', FixedKeys):
        live.collect(dest, CASE, None)
    assert exe == live.executables(args.version)
    assert run.manifest(run.ROOT, inputs) == inputs
    live.dump(dest / 'hashes.json', run.manifest(dest, ['stamp.json', 'session.json', '*.png']))
    print('saved', dest, flush=True)


if __name__ == '__main__':
    main()
