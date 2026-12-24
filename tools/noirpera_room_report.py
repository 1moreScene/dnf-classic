"""根据同一次 Game 受击与动作目录、Client 通道回归重建诺伊佩拉逐槽复核表。"""
from collections import Counter
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ARTIFACTS = ROOT / 'artifacts/noirpera'


def ids(values):
    """保留召唤次数，独立物件只列本轮观察到的不同编号。"""
    return '、'.join(str(v) if n == 1 else f'{v}×{n}' for v, n in sorted(Counter(values).items())) or '—'


def times(pair, field):
    """零毫秒是起始帧有效值，和整次没有观察到区分。"""
    return ' / '.join('—' if c[field] is None else str(c[field]) for c in pair)


def report():
    """逐行对齐原始槽号与方向，禁止拿禁受击的目录回放充当玩家扣血证据。"""
    rooms = json.loads((ARTIFACTS / 'room-contacts.json').read_text())
    gates = json.loads((ARTIFACTS / 'pathgates.json').read_text())
    plays = [p for r in rooms for p in r['combat']]
    assert len(rooms) == 12 and len(plays) == 98 and len(gates) == 8
    assert all('end_hp' in c for c in plays)
    hp = sum(c['first_hp_drop_ms'] is not None for c in plays)
    feedback = sum(c['first_effect_ms'] is not None for c in plays)
    assert all(c['exit_ms'] is not None and c['end_hp'] > 0 for c in plays)
    early = sum(c['first_hp_drop_ms'] is not None and c['first_hp_drop_ms'] <= c['exit_ms'] for c in plays)
    lines = [
        '# 诺伊佩拉逐房攻击与通道回放', '',
        '来源与限制见[诺伊佩拉机制记录](noirpera.md)。用 `tests/test_noirpera.py` 完成 Game 和 Client 回归后执行 `tools/noirpera_room_report.py` 更新本表。', '',
        '## 通道和墙体', '',
        '方向取 DGN 迷宫，位置取 MAP。按 OBJ 的 TIL 合并通行值后逐格比较。开门只改附件和移动受理，再装配同一份 TIL 不改变通行格。预留的 448 和 450 在这条迷宫没有实际摆放。', '',
        '| MAP | 可过门 OBJ | 墙体 OBJ | 通行值提高的格数 |', '| --- | --- | --- | --- |']
    for row in gates:
        entries = row['gates']
        doors = ids(g['object'] for g in entries if g['destination'] is not None)
        walls = ids(g['object'] for g in entries if g['destination'] is None)
        lines.append(f"| {row['map']} | {doors} | {walls} | {row['raised']} |")
    lines += ['', '## 原攻击槽与玩家反馈', '',
              f'每个已装载原槽按左、右朝向各跑一次，共 {len(plays)} 次。角色放在同一 Y，前方相距 35，调高生命上限并降低 STUCK 抗性。{hp} 次记录到 HP 下降，{feedback} 次记录到命中效果。其中 {early} 次在离开原槽前或当帧首次扣血，另 {hp-early} 次在后续一秒内首次扣血。窗口内包含派生对象、异常和后续动作，不能将窗口内的全部扣血都归因于起始动作，也不能据此计算命中率。', '',
              '时间为左 / 右朝向各自首次观察到的毫秒数，破折号表示本次没有观察到。OBJ 是来源物件域中观测到的编号并集。召唤和阵数取同一原槽关闭受击的独立回放。自然选招另取单体目标距离变化时的结果。需要同伴或前置状态的招式须再看组合回归，例如 7103 的十四只僵尸合体。']
    for row in rooms:
        audit = row['audit']
        lines += ['', f"### MAP {row['map']} · MOB {row['monster']}", '',
                  f"原摆放行 {row['row']}。单体自然选招观测槽号为 {ids(audit['natural']['states'])}。", '',
                  '| 原槽 | 主体 ANI | 首次扣血 | 首次命中效果 | 离开原槽 | OBJ | 召唤 MOB | 阵数 |',
                  '| --- | --- | --- | --- | --- | --- | --- | --- |']
        for slot in audit['slots']:
            pair = sorted((p for p in row['combat'] if p['slot'] == slot['slot']), key=lambda p: p['right'])
            assert [p['right'] for p in pair] == [False, True]
            children = ids(set(i for p in pair for i in p['objects']))
            summons = list(dict.fromkeys(ids(p['summoned']) for p in slot['plays']))
            circles = list(dict.fromkeys(str(p['circles']) for p in slot['plays']))
            columns = [str(slot['slot']), '`' + Path(slot['body']).name + '`',
                       times(pair, 'first_hp_drop_ms'), times(pair, 'first_effect_ms'), times(pair, 'exit_ms'),
                       children, ' / '.join(summons), ' / '.join(circles)]
            lines.append('| ' + ' | '.join(columns) + ' |')
    return '\n'.join(lines) + '\n'


if __name__ == '__main__':
    (ROOT / 'docs/pvf-script/noirpera-rooms.md').write_text(report())
