"""执行原怪物工厂，登记换态、起身和夜叉落地回调，生成公共分派表。"""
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
from reference_monster_get_up_exe import base_tables, transitions


def collect():
    """逐登记执行工厂，读取最终虚表；不把另有覆盖方法的怪物按普通领主处理。"""
    machine = Constructors()
    pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
    groups = defaultdict(list)
    special = defaultdict(list)
    for index in sorted(registry(pvf, 'monster')):
        row = dispatch(machine, index)
        table = int(row[2], 16)
        callback = machine.read(table + 0x5F4)
        groups[f'{callback:X}'].append(index)
        state = machine.read(table + 0x238)
        if state in (0x83F990, 0x843800, 0x85AB10):
            special[f'{state:X}'].append(index)
        ctor = int(row[1], 16)
        # 813630 自身写 +3104，其余走 813550 初始化。再核对状态消费者。
        if ctor == 0x813630 or any(op == 'call' and arg == '0x813550' for _, op, arg in machine.code(ctor)):
            site = {0x80BB40:0x80BB8F, 0x80BF00:0x80BF8D, 0x80C180:0x80C184,
                    0x80CD00:0x80CE1D, 0x80DAC0:0x80DAD9, 0x810780:0x810874}[state]
            assert machine.code(site)[0][1:] in (('call','0x80b950'), ('jmp','0x80b950'))
            special['80B950'].append(index)
        if callback == 0x81C290:
            special[f'{machine.read(table + 0x6F0):X}'].append(index)
        if callback in (0x863790, 0x8638D0, 0x86CE80, 0x87D930):
            assert any(op == 'call' and arg == '0x500a60' for _, op, arg in machine.code(callback))
    return dict(exe_sha256=hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest(),
                pvf_sha256=hashlib.sha256(pvf.data).hexdigest(),
                scope='7C22C0 工厂、+238 与 +5F4、夜叉 +6F0。隔离执行在 50F1D7 省略新动作安装，创建及通知仅记录实参。',
                special=dict(sorted(special.items())), transitions=transitions(), base_tables=base_tables(pvf),
                callbacks=dict(sorted(groups.items())), original=getup_bombs())


def source(report):
    """先按换态和落地入口分派，再处理公共起身虚表与调用基类的覆盖。"""
    lines = ['//! 由 tools/monster_getup_evidence.py 读取 7C22C0 的 +238、+5F4、+6F0 生成。',
             'use super::Route;', '', '/// 起身直接创建和公共概率回调可在同一状态切换中执行。',
             '#[rustfmt::skip]', 'pub(super) fn route(index: u16) -> Route {', '    match index {']
    routes = {'80B950':'Knight','843800':'MetaCow','83F990':'Captain','85AB10':'Heart',
              '81BD60':'Hunter','81C340':'Master','81C3D0':'Alex',
              '806D30':'Platany','86EAB0':'CosmoFiend'}
    for method in ('7FDD70','845AD0','851E90','854710','861840'):
        routes[method] = 'None'
    for method, indices in [*report['special'].items(), *report['callbacks'].items()]:
        if method in ('500A60','863790','8638D0','86CE80','87D930','81C290'):
            continue
        arm = ' | '.join(map(str, indices))
        lines.append(f'        {arm} => Route::{routes[method]}, // {method}')
    lines += ['        _ => Route::Boss, // 500A60，包括四处直接调用它的覆盖。', '    }', '}', '']
    return '\n'.join(lines)


def main():
    """输出原版证据及公共分派表；不修改原 EXE、PVF 或素材包。"""
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('--write', action='store_true')
    args = cli.parse_args()
    report = collect()
    path = ROOT / 'docs/pvf-script/evidence/monster-get-up.json'
    target = ROOT / 'crates/game/src/dungeon/battle/get_up/factory.rs'
    if args.write:
        path.write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n')
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(source(report))
    print(sum(map(len, report['callbacks'].values())), '个登记，', len(report['original']), '组公共回调，', len(report['transitions']), '组换态与起跳')


if __name__ == '__main__':
    main()
