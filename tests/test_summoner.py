"""原 EXE 游标、完整职业登记和真实 Rust 回放的入口。"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from summoner_evidence import build, OUT


def test_summoner():
    """从相同原件重新提取，不把 Rust 执行结果写回基准。"""
    d = build()
    assert json.loads(OUT.read_text('utf8')) == json.loads(json.dumps(d))
    assert d['pvf'] == 'a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697'
    assert set(d['skills']) == {*range(20, 26), 30, *range(44, 55), *range(75, 83), 108}
    assert d['summons'] == [*range(21, 26), *range(44, 48), *range(76, 81), 82]
    assert d['initial'] == [48, 1, 18, 1, 25, 1, 37, 1, 43, 1, 108, 1]
    assert d['awakened'] == [75, 1]
    assert d['skills'][44]['consume item'] == [0, 110, 400]
    assert d['equipment']['samples'][34236]['required'] == [91]
    assert [sum(v.values()) for v in d['equipment']['linked'].values()] == [100, 704, 5395]
    assert sum(i == 33655 and s in (25, 44) for i, s, *_ in d['equipment']['rows']) == 6
    assert d['aura_comparison'] == [[a, b, int(a >= b)] for a in range(1, 4) for b in range(1, 4)]
    assert len(d['damage_deal']) == 48
    for level,percent,active,attached,damage,remaining,calls in d['damage_deal']:
        part = damage*percent//100 if active and attached else 0
        assert remaining == damage-part
        assert calls == ([[1000-part,1,0]] if active and attached else [])
    assert len(d['expenses']) == 200
    assert len(d['commands']) == 56
    assert len(d['releases']) == 120
    for skill in d['summons']:
        rows = [v for v in d['commands'] if v['skill'] == skill]
        normal, passive, capped = rows[:3]
        assert normal['args'][2] == passive['args'][2] == skill
        assert normal['args'][3] * 98 // 100 == passive['args'][3]
        assert 'used' not in capped and 'args' not in capped
        if skill in [47, 76, 77, 78, 79]:
            assert all('used' not in row for row in rows[3:])
        if skill == 82:
            assert 'used' not in rows[-2] and rows[-1]['hp_after'] == 1
    print('27 项技能，56 组原指令施法，48 组伤害分担，120 组交付，200 组武器消耗与冷却，24,332 条装备登记通过')


def rust_tests():
    """统一低并发运行原有赫德尔回归、新增职业与增量资源测试。"""
    for package, target, filters in [
        ('dnf-game','summoner-game',['summon','mage_melee_','fighter_brawler_strikes_appendage_order',
                                      'fighter_nen_tiger_notification_damage_and_expiry','doll_']),
        ('dnf-server','summoner',['summoner']),
    ]:
        command = ['cargo', 'test', '--locked', '--offline', '-j1', '-p', package,
                   '--config', 'profile.test.package.dnf-game.opt-level=0']
        if package == 'dnf-game':
            command.append('--lib')
        env = dict(os.environ, CARGO_TARGET_DIR=str(ROOT/'target'/target), CARGO_PROFILE_TEST_DEBUG='0')
        subprocess.run(command + [filters[0], '--', *filters[1:], '--test-threads=1'],
                       cwd=ROOT, check=True, env=env)
    subprocess.run([sys.executable, '-X', 'utf8', 'tools/summoner_client_replay.py', '--all-weapons'],
                   cwd=ROOT, check=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--rust', action='store_true', help='追加 Rust 游戏、服务端和客户端验证')
    args = parser.parse_args()
    test_summoner()
    if args.rust:
        rust_tests()
