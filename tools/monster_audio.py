"""从 Citris-60 工厂及构造链生成普通怪物的对象声音槽。"""
import argparse
from collections import defaultdict
from pathlib import Path

from audit_monster_audio_ctor import ROOT, collect, Constructors

OUTPUT = ROOT / "crates/game/src/dungeon/battle/ai_sound/constructor.rs"
FIELDS = {"1F3C": "entry", "1F7C": "damage", "1FF4": "die", "20E4": "attack",
          "2698": "appear", "29F8": "ambient", "118": "create",
          "30CC": "wake", "30E8": "pursuit"}


def dispatches(machine):
    """按构造当时的虚表解析 +6F0 尾调用。父类尚未构造完成时不可用最终虚表代替。"""
    result = {}
    for ctor, vt, init, site, entry in [
        (0x7bba10, 0xe31d34, 0x8242e0, 0x824310, 0x82a5f0),
        (0x7bbc40, 0xe3324c, 0x8245d0, 0x8245e0, 0x82aa70),
    ]:
        code = machine.code(ctor)
        index = next(i for i, (_, op, arg) in enumerate(code) if (op, arg) == ('call', hex(init)))
        assert code[index - 1][1:] == ('mov', f'dword ptr [esi], {hex(vt)}')
        assert any(pc == site and op == 'jmp' and arg.endswith('+ 0x6f0]')
                   for pc, op, arg in machine.code(init))
        assert machine.read(vt + 0x6f0) == entry
        result[site] = entry
    return result


def verify_path(machine, dispatch, path, site):
    """逐级排除横跨目标的跳转。条件调用必须另审原分支，不能无条件生成。"""
    for i, entry in enumerate(path):
        code = machine.code(entry)
        stop = site if i + 1 == len(path) else next(
            pc for pc, op, arg in code if dispatch.get(pc) == path[i + 1]
            or (op == "call" and arg == hex(path[i + 1]))
        )
        for pc, op, arg in code:
            if pc < stop and op.startswith("j"):
                assert arg.startswith("0x") and int(arg, 16) <= stop, (hex(pc), op, arg)


def read_slots():
    """只装末次有效写入。构造中直接发声的 +118 与死亡、受击等固定槽相互独立。"""
    machine = Constructors()
    dispatch = dispatches(machine)
    table = defaultdict(dict)
    for idx, _, _, chain, site, slot, name, status, _ in collect(dispatch=dispatch):
        soldier = slot in ('30CC', '30E8')
        if status not in ("last", "single", "direct") and not soldier:
            continue
        if slot == '4498C0':
            # 7C9455 检查全局计数。客户端 room_loop(19) 已按存活实例数统一管理。
            assert idx == "60011" and name == "ROBOT_ALERT_LOOP"
            continue
        path = tuple(int(pc, 16) for pc in chain.split(">"))
        pc = int(site, 16)
        verify_path(machine, dispatch, path, pc)
        if slot == '29F8':
            # 507E70 只在这四个调用点安装上下界。直接写 +29F8 的石像没有启动计时。
            code = machine.code(path[-1])
            args = [arg for at, op, arg in code if pc < at < pc + 0x28 and op == 'push']
            assert args[:2] == ["0x2710", "0x1388"], (site, args)
        if slot == '118':
            assert site in ('7EE537', '872C38', '8756C4')
        row = table[int(idx)]
        # 8101C1、8101DF 在父类写入之后替换唤醒和追踪声。
        assert slot not in row or soldier and site in ("8101C1", "8101DF"), (idx, slot)
        row[slot] = name, site
    return table


def generate(table):
    """按完全相同的槽合并编号，保留原写入地址和字符串尾空格。"""
    groups = defaultdict(list)
    for idx, slots in table.items():
        key = tuple((field, slots[slot][0]) for slot, field in FIELDS.items() if slot in slots)
        groups[key].append(idx)
    lines = [
        "//! 由 tools/monster_audio.py 读取 Citris-60 的 7C22C0 构造链生成。",
        "//! 注释为原版字符串压栈地址。空槽、被派生类覆盖的名称及未启动的计时器不发声。",
        "use super::{Slots, EMPTY};", "",
        "/// 同一原生类可对应多个模板，只有完整声音配置一致才共用一个分支。",
        "#[rustfmt::skip]", "pub(super) fn for_id(id: u16) -> &'static Slots {", "    match id {",
    ]
    for key, ids in groups.items():
        writes = sorted({site for idx in ids for _, site in table[idx].values()})
        lines.append('        // ' + '、'.join(writes))
        lines.append('        ' + ' | '.join(map(str, ids)) + ' => &Slots {')
        lines.extend(f'            {field}: Some("{name}"),' for field, name in key)
        lines.extend(['            ..EMPTY', '        },'])
    lines.extend(['        _ => &EMPTY,', '    }', '}', ''])
    return '\n'.join(lines)


def main():
    """写入或校验 Rust 生成表，不修改历史审计结果。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    table = read_slots()
    source = generate(table)
    if args.check:
        if OUTPUT.read_text(encoding='utf-8') != source:
            raise SystemExit(f'请重新运行 {Path(__file__).name}')
    else:
        OUTPUT.parent.mkdir(exist_ok=True)
        OUTPUT.write_text(source, encoding='utf-8')
    print(len(table), '个编号', sum(map(len, table.values())), '处')
    for slot, field in FIELDS.items():
        print(slot, field, sum(slot in row for row in table.values()))


if __name__ == '__main__':
    main()
