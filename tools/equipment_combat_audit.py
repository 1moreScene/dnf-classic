"""从 Citris-60 全量登记提取对战条件，列出专属装备的表现来源。"""
import csv
import io
import re
from collections import Counter


def mode_records(entries, read, fields, walk, label):
    """读取整份 LST，不以装备工厂的派生类型作为脚本扫描的门槛。"""
    table = io.StringIO()
    writer = csv.writer(table, delimiter='\t', lineterminator='\n')
    writer.writerow(['编号', '名称', '脚本', '原模式与修正声明'])
    counts = Counter()
    material_items = {}
    unresolved = []
    descriptions = {}
    definitions = {}
    by_id = {}
    for item in entries:
        tree = fields(read(item['path']))
        name = next((label(a[0]) for k, a, _ in tree if k == '[name]' and a), '')
        if '(旧)' in name:
            counts['excluded'] += 1
            continue
        counts['checked'] += 1
        rules = []
        for k, args in walk(tree):
            if k.endswith('[consume item]'):
                material_items.setdefault(item['id'], []).append([name, *map(int, args)])
            if 'explain' in k:
                for ref in args:
                    try:
                        desc = label(ref)
                    except KeyError:
                        counts['missing_explanations'] += 1
                        unresolved.append([item['id'], ref])
                        continue
                    if re.search('决斗|对战|pvp', desc, re.I):
                        descriptions.setdefault(item['id'], []).append(f'{k} {desc}')
                        definitions[item['id']] = (name, item['path'])
            if 'pvp' in k.lower() or k.endswith('[module]') or any('pvp' in v.lower() for v in args):
                rules.append(k + ' ' + ' '.join(args))
                counts[k] += 1
        if rules:
            by_id[item['id']] = ' | '.join(rules)
            writer.writerow([item['id'], name, item['path'], by_id[item['id']]])
    counts['with_rules'] = len(by_id)
    # 14059 没写 EQU 模式标记。26020 仅介绍称号来历。
    assert descriptions.keys() - by_id.keys() == {14059, 26020}
    summary = io.StringIO()
    desc_writer = csv.writer(summary, delimiter='\t', lineterminator='\n')
    desc_writer.writerow(['编号', '名称', '脚本', '原说明', '核查依据'])
    for number in sorted(descriptions):
        detail = '称号来历，无战斗数值' if number == 26020 else mode_result(number, by_id)
        desc_writer.writerow([number, *definitions[number], ' | '.join(descriptions[number]), detail])
    counts['descriptions'] = len(descriptions)
    evidence = dict(counts, unresolved=unresolved, script_materials=material_items)
    return table.getvalue(), summary.getvalue(), by_id, evidence


def followup_sources(game, callbacks, followup):
    """对第二批逐项核对项目代码入口，区分已由通用脚本执行的两项。"""
    result = {}
    for path, ids in [
        ('character/equipment_effects/specific.rs', (
            10054,10068,10086,10092,10094,10871,10872,10876,11253,11259,11634,14059,
            14457,14468,18909,20116,22078,26030,26031,26033,26057,26070,26080,
            27063,27514,27555,29119,29346,29955,29976,30227,31657,33331,33630,35658,
            39352,39361,39394)),
        ('character/equipment_effects/attack/native.rs', (
            10065,10070,10100,10457,11274,14069,14074,20115,22069,24121,27074,27500,27547,
            27715,29695,31630,33035,33635,33643,33931,35038,39378,39396)),
        ('character/equipment_effects.rs', (10142,)),
        ('character/active_status.rs', (22076,)),
        ('character/runtime.rs', (20138,)),
        ('jobs/mage/common/warp/mod.rs', (33636,)),
        ('character/equipment_effects/damage.rs', (33061,)),
        ('dungeon/battle/equipment.rs', (14897,22110,24119)),
    ]:
        code = (game / path).read_text()
        for number in ids:
            assert re.search(rf'\b{number}\b', code), number
            result[number] = path
    assert 'specific.chaser()' in (game / 'jobs/mage/battle_mage/chaser/mod.rs').read_text()
    result[10472] = 'jobs/mage/battle_mage/chaser/mod.rs'
    assert '27055' in (game.parents[1] / 'client/src/dungeon/equipment/native.rs').read_text()
    result[27055] = 'client/src/dungeon/equipment/native.rs'
    result[24060] = 'EQU 出血由 2D、0E 执行一次'
    result[30253] = 'EQU 眩晕与绝对追加伤害各执行一次'
    assert result.keys() == callbacks.keys() | followup.keys(), result.keys() ^ (callbacks.keys() | followup.keys())
    return result


def visuals(number, tree, walk):
    """列已确认的 ANI、技能、对象和状态消费者。未见单独动画不等于原版不存在。"""
    paths = ['称号 ' + name for k, vals in walk(tree) if k == '[custom animation]' for name in vals]
    known = {
        10065: '48063 CNMineTrap，CryPlantBasic / CryPlantAttack / GrassDestroy',
        10070: '48066 火属性反击', 14069: '48066 火属性反击',
        10087: '20011 卡赞', 11274: '20011 卡赞', 24070: '20011 卡赞',
        10092: '远古魔法书 MP 恢复起始、循环及图标 29', 33630: '远古魔法书 MP 恢复起始、循环及图标 29',
        10094: '光之兵刃 CNEnchantWeapon、BuffIcon 2',
        10472: '炫纹原有对象，改变本次等级', 10876: '21008 螺旋彗星落冲击波',
        20116: '60030 弗利特召唤', 20117: '20013 普戾蒙',
        20138: '跳跃重力与落地动作', 22069: '48058 CloudKill', 27961: '48058 CloudKill',
        29057: '48058 CloudKill', 26030: '公共霸体', 26031: '无敌透明度',
        26033: 'FortuneCoinGood / FortuneCoinBad、COIN_BOUND、失败雷击',
        27055: '自身睡眠及恢复', 27074: '48032 冰冻针刺',
        27547: '40008 ShootingStarExp', 27715: '40008 ShootingStarExp',
        27651: '5A7C10 普通命中及 HP 变化，未找到单独削血动画',
        29070: '混乱', 29119: '冰属性附魔', 33061: '双方沿用死亡动作',
        33335: '眩晕', 33636: 'WarpCloud、23001 替身草人',
        35038: '44002 DarkThunderBolt', 39396: '30054 EarthQuake / EarthQuakeRing',
        22125: '冰波预警及对象', 36266: '雷击预警及对象', 20132: '追加召唤',
    }
    if number in known:
        paths.append(known[number])
    if number in (27080,27965,29974,31365,31374,31965,39381):
        paths.append('40002 火焰爆炸')
    if number in (27500,27518,27674,29668,31052,31060,31630,31957,39364):
        paths.append('42003…42006 按登记元素即时命中，OBJ 无独立主动画')
    for key, values in walk(tree):
        if key.endswith(('[active status]', '[buff]', '[summon monster]', '[passive object]', '[summon apc]', '[knockback]', '[thorn]', '[disenchant]')):
            paths.append(key + ' ' + ' '.join(values))
    return '、'.join(paths) or '沿用属性、动作或普通命中，未发现独立动画'


def mode_result(number, by_id):
    """专属倍率和 EQU 条件分列，区分原版反汇编与脚本依据。"""
    if number in by_id:
        return by_id[number]
    return {
        14059: '59FB20 → 441A70，远程伤害乘 0.9，通常乘 0.7',
        24081: '59F8D0 → 470BD0、441A70，人型护甲破招武器和力量增量各 25%，通常 50%',
        27651: '5A7C10 请求当前 HP × 0.8，未见按精英、领主或模式分档',
        20115: '5A6D50 识别神枪手子弹，确认消耗后减半',
    }.get(number, '沿用公共模式规则，未见另设专属对战倍率')
