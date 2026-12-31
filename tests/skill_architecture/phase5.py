"""第五阶段只读核对。逐个比对实际调用位置与主表。业务行为由独立 Rust 测试和回放验证。"""
import csv
import re
import sys

from phase4 import ROOT, api
from skill_sources import mask

SRC = ROOT / 'crates/game/src/jobs'
UPPER = 'swordman/common/upper_slash/mod'
PUNCH = 'gunner/mechanic/gaebolg/mod'
C4 = 'gunner/spitfire/c4/mod'
CONTACT = 'gunner/spitfire/c4/contact'
TACTICAL = 'gunner/spitfire/mod'
ACTIONS = 'gunner/callbacks'


def position(file, function, *, owner=None):
    """按文件及可选的 impl 定位生产实现。空受体限定模块函数，排除同名转发。"""
    path = SRC / (file + '.rs')
    lines = mask(path.read_text()).splitlines()
    candidates = api.definitions(path)[function]
    if owner == '':
        candidates = [n for n in candidates if not lines[n - 1][0].isspace()]
    elif owner:
        blocks = [(n, lines.index('}', n)) for n, line in enumerate(lines) if line == f'impl {owner} {{']
        candidates = [n for n in candidates if any(a < n - 1 < b for a, b in blocks)]
    start, = candidates
    indent = re.match(r'\s*', lines[start - 1])[0]
    stop = lines.index(indent + '}', start)
    return (f'{path.relative_to(ROOT)}:{start}#{function}',
            [(n + 1, lines[n]) for n in range(start, stop)])


def calls(rows):
    """从 0627 原名和动态后缀反查每个动作，限定实际分派所在函数。"""
    for name, source, inputs, enter, tick, leave in (
        ('UpperSlash', UPPER, ('swordman/mod', 'process'), ('swordman/attack', 'enter_common'),
         ('swordman/attack', 'advance_attack'), ('swordman/attack', 'leave_attack')),
        ('GaebolgPunch', PUNCH, (ACTIONS, 'process'), (ACTIONS, 'onSetState_Gunner'),
         (ACTIONS, 'onProc_Gunner'), ('gunner/mechanic/awakening/mod', 'transition')),
        ('C4Remote', C4, (TACTICAL, 'process'), (TACTICAL, 'enter'),
         (TACTICAL, 'advance'), (TACTICAL, 'transition')),
    ):
        for key, caller in [('B146', inputs), ('B134', enter), ('B130', tick), ('B122', leave)]:
            yield key, name, source, *caller
        if source != UPPER:
            yield 'B132', name, source, source, rows['B130']['参考API名'] % name
    yield 'B51', 'C4Remote', C4, TACTICAL, 'clear_room'
    yield 'B105', 'C4Remote', CONTACT, TACTICAL, 'gunner_body_contact'
    yield 'B110', 'C4Remote', C4, TACTICAL, 'receive_c4_effect'
    for source, caller, keys in (
        ('basic', 'request_matched_skill', 'A1011'),
        (UPPER, 'onSetState_UpperSlash', 'A1096'),
        (UPPER, 'begin', 'A1095 A1094 A1098 A1047 A1097'),
        (PUNCH, 'onProc_GaebolgPunch', 'A1013 A1015 A1026'),
        ('gunner/mechanic/gaebolg/object', 'packet', 'A1096 A1048 A1094'),
        ('gunner/mechanic/gaebolg/object', 'create', 'A1241'),
        ('gunner/spitfire/c4/inventory', 'equip', 'A1048'),
        ('gunner/spitfire/c4/inventory', 'gauge', 'A10'),
        (C4, 'stock', 'A10'),
        (C4, 'checkExecutableSkill_C4Remote', 'A1049 A1096 A1011'),
        (C4, 'throw', 'A10 A4 A781'),
        (C4, 'onProcCon_C4Remote', 'A200 A1242'),
        (CONTACT, 'onAttack_C4Remote', 'A1096 A1048 A1047 A1094'),
        (CONTACT, 'attach', 'A1063'),
    ):
        for key in keys.split():
            yield key, None, None, source, caller


def main():
    """只采集所列消费者，分开校验角色返回和状态回调。"""
    with (ROOT / 'docs/skill-architecture/0627-rust.tsv').open(encoding='utf-8-sig') as src:
        rows = {r['编号']: r for r in csv.DictReader(src, delimiter='\t')}
    api.require('#onAttack_C4Remote' not in rows['B44']['Rust入口'], 'B44 缺少整数返回证据')
    out = csv.writer(sys.stdout, delimiter='\t', lineterminator='\n')
    out.writerow(['编号', '入口', '调用方', '调用行'])
    for key, suffix, source, file, caller in calls(rows):
        row = rows[key]
        name = row['参考API名'].split('.')[-1]
        if suffix:
            name %= suffix
            link, _ = position(source, name)
            api.require(link in row['Rust入口'].split(' | '), (key, link))
            api.require(row['参数类型或声明'].startswith('(IRDSQRCharacter'), key)
            api.require(row['返回读取'] == ('bool' if key == 'B146' else 'void'), key)
        owner, lines = position(file, caller)
        hits = [str(n) for n, line in lines if re.search(r'\b' + re.escape(name) + r'\s*\(', line)]
        api.require(hits and (not suffix or len(hits) == 1), (key, name, owner, hits))
        out.writerow([key, name, owner, ','.join(hits)])


if __name__ == '__main__':
    main()
