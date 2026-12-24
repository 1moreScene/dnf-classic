"""执行原怪物工厂，登记 +5F4 起身回调；普通领主与宇宙恶魔的原角色限制分开保存。"""
from collections import defaultdict
import argparse
import hashlib
import json
import sys

from monster_reaction_evidence import Constructors, ROOT
sys.path.insert(0, str(ROOT / 'tests'))
from reference_pvf import Archive
from test_monster_slot_evidence import dispatch
from audit_death_actions import registry
from reference_cosmofiend_exe import getup_bombs


def collect():
    """逐登记执行工厂，读取最终虚表；不把另有覆盖方法的怪物按普通领主处理。"""
    machine = Constructors()
    pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
    groups = defaultdict(list)
    for index in sorted(registry(pvf, 'monster')):
        row = dispatch(machine, index)
        table = int(row[2], 16)
        groups[f'{machine.read(table + 0x5F4):X}'].append(index)
    return dict(exe_sha256=hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest(),
                pvf_sha256=hashlib.sha256(pvf.data).hexdigest(),
                scope='50EF20 的原状态 4 到 1 调 +5F4；工厂域与两份创建回调的隔离执行，不是死亡回调',
                callbacks=dict(sorted(groups.items())), original=getup_bombs())


def source(report):
    """普通方法只对角色 3/8 生效，86EAB0 去掉该门；其他原生回调交给各自的实现。"""
    lines = ['//! 由 tools/monster_getup_evidence.py 执行 7C22C0 并读取 +5F4 生成。', '',
             '/// 500A60、86EAB0 的资格门；其他覆盖方法不能按普通领主回调兼容。',
             '#[rustfmt::skip]', 'pub(super) fn enabled(index: u16, role: u8) -> bool {', '    match index {']
    for method, indices in report['callbacks'].items():
        if method == '500A60':
            continue
        arm = ' | '.join(map(str, indices))
        lines.append(f'        {arm} => {str(method == "86EAB0").lower()}, // {method}')
    lines += ['        _ => crate::combat::is_boss(role), // 500A60；编号先由 monster.lst 校验。', '    }', '}', '']
    return '\n'.join(lines)


def main():
    """输出原版证据及公共分派表；不修改原 EXE、PVF 或素材包。"""
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('--write', action='store_true')
    args = cli.parse_args()
    report = collect()
    path = ROOT / 'docs/pvf-script/evidence/monster-get-up.json'
    path.write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n')
    target = ROOT / 'crates/game/src/dungeon/battle/get_up/factory.rs'
    if args.write:
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(source(report))
    print(sum(map(len, report['callbacks'].values())), '个登记，', len(report['original']), '组原回调执行')


if __name__ == '__main__':
    main()
