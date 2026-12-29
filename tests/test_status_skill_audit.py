"""从两份 PVF 重建职业清单，并把逐项取证的属性交给原 EXE 选帧。"""
import hashlib
import re
import sys
import unittest

from reference_game_windows_exe import OriginalGameWindows, ROOT
from reference_pvf import Archive, CITRIS_SHA256, WIDE_SHA256
from version_manifest import load_sources
from status_icon_catalog import skill_catalog

TABLE = ROOT / 'docs/resources/status-skill-audit.tsv'
# 仅用于输出审计文档。每个二元组给出挂接时的能力种类和典型符号，第二列只作符号输入。
COMMON = {
    175: ('完成施放，跳跃力', [(8, 1)]),
    176: ('完成施放，智力', [(1, 1)]),
    180: ('完成施放，施法中按概率判定霸体，独立头顶图像', []),
}
SWORD = {
    3: ('完成施放，格挡概率附加', []),
    18: ('鬼影步专用附加', []),
    23: ('选中受体，首帧对应力量，学会 63 后另取四项', [(0, 1), (10, 1), (11, 1), (5, -1), (32, -1)]),
    25: ('同队实际入阵，力量和智力', [(0, 1), (1, 1)]),
    30: ('暗属性抗性专用附加', []),
    34: ('低血条件成立并出手，物防和硬直', [(5, 1), (34, 1)]),
    36: ('阵本身无属性行，实际冰冻另走异常 1', []),
    38: ('完成施放，武器物攻和物理暴击合并', [(4, 1), (15, 1)]),
    40: ('暴走专用附加，与 23 互斥', []),
    41: ('敌方入阵，专用附加投影抗性与魔防', []),
    47: ('刻印数量和专用投影', []),
    52: ('开启后同队受益者，两类暴击，敌方掉血另计', [(15, 1), (16, 1)]),
    75: ('敌方被罗刹附身，逐只计时，异常另计', [(10, -1), (5, -1), (34, -1)]),
    76: ('血之狂暴开关和专用投影', []),
    84: ('残影附加，受击消耗', []),
}
FIGHTER = {
    8: ('分身物件', []),
    20: ('完成施放，专用霸体附加', []),
    30: ('选中受体，光属性附魔', []),
    31: ('选中受体，攻速和施放速度，命中停顿跳过', [(10, 1), (30, 1), (12, 1)]),
    36: ('选中受体，装备魔防，光抗另计', [(32, 1)]),
    37: ('完成施放，减攻速和加力量，命中停顿跳过', [(10, -1), (0, 1), (30, -1)]),
    38: ('涂毒附加，命中的异常另计', []),
    39: ('完成施放，物理暴击和命中率', [(15, 1), (33, -1)]),
    40: ('按球结算，物防行无期限且类别为零', []),
    42: ('念气罩范围保护', []),
    43: ('双重投掷附加', []),
    44: ('挑衅目标，专用失误率和怪物抗性', []),
    50: ('暴力抓取附加', []),
    69: ('分身及爆炸物件', []),
    79: ('本体空表，队员移速子项无期限且类别为零', []),
    91: ('柔化次数表盘', []),
}
GUNNER = {
    30: ('装填到本人或支援对象，消耗发数，头顶图像 15', []),
    33: ('完成施放，跳射次数，头顶图像 17', []),
    37: ('完成施放，滑铲命中，头顶图像 18', []),
}
MAGE = {
    2: ('完成施放，施放速度', [(12, 1)]),
    28: ('敌方名单三种减速，后两帧仅成功驱散后给施法者', [(10, -1), (11, -1), (12, -1), (0, 1), (1, 1)]),
    29: ('已有智力行且附加仍有效时重施，点亮本身不登记', [(1, 1)]),
    30: ('开启时本人，物防、装备魔防和体力，关闭移除', [(5, 1), (32, 1), (3, 1)]),
    37: ('护盾专用附加', []),
    40: ('自动生成炫纹，命中增益另计', []),
    41: ('本人及选中的队员分别获智力', [(1, 1)]),
    43: ('舒露露范围内的敌对受体减装备魔防，截断为零取 04', [(32, -1), (32, 0)]),
    44: ('桑德尔挑衅的敌对受体零值魔防，同队光环加物防', [(32, 0), (5, 1)]),
    45: ('契约召唤，未见给角色登记行', []),
    46: ('路易丝同队光环按所选动作给智力或 MP 恢复', [(1, 1), (29, 1)]),
    47: ('光环限同队精灵', []),
    81: ('狂化投给召唤兽', []),
    89: ('寒冰粉武器效果，命中异常另计', []),
    90: ('猛毒粉武器效果，命中异常另计', []),
    97: ('幸运棒棒糖次数', []),
}
PRIEST = {
    13: ('状态 3 同队入圈，十字架和念珠共用 01，图腾、镰刀、战斧各取一帧',
         [(15, 1), (0, 1), (10, 1), (11, 1), (33, -1)]),
}
# 这九项的原版头顶图像、武器附加与机器人指令另有记录，需同时核对玩家技能允许表。
GUNNER_EFFECTS = {
    1: ('装填，受体头顶 13，攻击命中另计', []),
    2: ('装填，受体头顶 14，攻击命中另计', []),
    31: ('本人或所选枪手的限时贯穿附加，头顶 51', []),
    38: ('本人或所选枪手的限时硬直附加，头顶 50', []),
    43: ('范围内角色获得伪装附加', []),
    46: ('本人头顶 19，光环能力仅给限定机器人', []),
    50: ('向本人所属机器人下达引爆指令', []),
    60: ('完成施放，本人头顶 35', []),
    62: ('完成施放，本人头顶 36', []),
}
GUNNER.update(GUNNER_EFFECTS)
# 以下两组为圣职者原版证据。
ORIGINAL_BLESS = {
    7: ('选中者的武器物攻，头顶 41', [(4, 1)]),
    19: ('选中者的生命与法力上限附加，头顶 43', []),
    20: ('选中者的守护徽章附加，头顶 42', []),
    21: ('头顶 40，持有者与范围内同队受体的攻速、移速和硬直', [(10, 1), (11, 1), (34, 1)]),
    22: ('选中者的圣光守护附加，头顶 44', []),
    23: ('选中者的光之复仇附加，头顶 39', []),
    26: ('范围名单内回复与保护', []),
    45: ('同队范围名单，力量和智力', [(0, 1), (1, 1)]),
    53: ('选中者的武器魔攻、智力、体力、精神，一级后两行零值', [(31, 1), (1, 1), (3, 0), (2, 0)]),
}
ORIGINAL_FIELD = {
    35: ('本人幻影化身附加，图像单独提供', []),
    39: ('压制符内敌对受体，移速、跳跃和命中率下降', [(11, -1), (8, -1), (33, 1)]),
    40: ('落雷符的物件分支跳过压制符范围属性', []),
    47: ('本人力量和命中率，能力 35 无帧', [(0, 1), (33, -1), (35, 1)]),
    48: ('本人智力和施放速度', [(1, 1), (12, 1)]),
    51: ('选中一人，生命恢复', []),
    52: ('按同队名单解除异常', []),
    55: ('选中一人，生命恢复', []),
    69: ('玄武范围内队友的 MP 恢复，抓取另计', [(29, 1)]),
    70: ('单只白虎范围内队友的跳跃力和移速，光属性另计', [(8, 1), (11, 1)]),
}
JOBS = [
    ('swordman', '鬼剑士', 122, SWORD, 0), ('fighter', '格斗家', 125, FIGHTER, 0),
    ('gunner', '男神枪手', 120, GUNNER, 0), ('mage', '魔法师', 138, MAGE, 0),
    ('priest', '圣职者', 130, PRIEST, 19), ('atgunner', '女神枪手', 120, GUNNER, 0),
]


def inventory():
    """逐条读取列表与 SKL。未实装的玩家技能保留编号，不把空格当作不显示的结论。"""
    client = load_sources()['client']
    pvf, wide = Archive.open(client/'Script.pvf'), Archive.open(ROOT/'dnf-client/Script.pvf')
    assert hashlib.sha256(pvf.data).hexdigest() == CITRIS_SHA256
    assert hashlib.sha256(wide.data).hexdigest() == WIDE_SHA256
    exe = OriginalGameWindows()
    names = dict(re.findall(r'^([^>\r\n]+)>([^\r\n]*)',
                            (client/'Strings/skill.txt').read_bytes().decode('gbk', 'replace'), re.M))
    out = ['职业\t编号\t原版名称\t项目玩家入口\t原版能力前景（十六进制）\t触发与受体\t脚本\t分项记录']
    for job, label, count, catalog, missing in JOBS:
        lst = 'skill/'+job+'skill.lst'
        assert pvf.read(lst) == wide.read(lst)
        entries = re.findall(rb'(\d+)\s+\x60([^\x60]+)\x60', pvf.read(lst))
        assert len(entries) == count
        seen = set()
        for number, suffix in entries:
            path = 'skill/'+suffix.decode('cp949').lower()
            data = pvf.read(path)
            assert data == wide.read(path), path
            if not any(b'(BUFF)' in cmd for cmd in re.findall(rb'\[command\](.*?)\[/command\]', data, re.S)):
                continue
            index = int(number)
            assert index not in seen
            seen.add(index)
            key = re.search(rb'\[name\]\s*<\d+::([^>]+)>', data)[1].decode('cp949')
            name = names[key]
            item = COMMON.get(index, catalog.get(index))
            if item is not None:
                state = '通用' if index in COMMON else '职业'
                doc = 'swordman' if index in COMMON else 'gunner-priest' if job.endswith('gunner') or job == 'priest' else job
                doc = f'status-audit-{doc}.md'
                if job.endswith('gunner') and index in GUNNER_EFFECTS:
                    doc = 'status-original-gunner.md'
            else:
                state = '未实装'
                if job == 'priest' and index in ORIGINAL_BLESS:
                    item, doc = ORIGINAL_BLESS[index], 'status-original-priest-bless.md'
                else:
                    assert job == 'priest'
                    item, doc = ORIGINAL_FIELD[index], 'status-original-priest-field.md'
            reason, rows = item
            selected = dict.fromkeys(exe.call(0xa42bd0, exe.manager, *entry) for entry in rows)
            frames = '、'.join(f'{n:02X}' for n in selected if n != 0x74) or '无'
            out.append(f'{label}\t{index}\t{name}\t{state}\t{frames}\t{reason}\t{path}\t{doc}')
        assert seen >= catalog.keys() | COMMON.keys()
        assert len(seen) == len(catalog)+len(COMMON)+missing, job
    assert len(out) == 110
    return '\n'.join(out)+'\n'


class SkillAudit(unittest.TestCase):
    """使逐项记录随命令、资源、受体或原版分派变动失效。"""

    def test_entries(self):
        """复查六职业命令、通用技能重复数及原始名称。"""
        rows = inventory()
        self.assertEqual(rows, TABLE.read_text())
        self.assertEqual([rows.count('\t'+key+'\t') for key in ('通用', '职业', '未实装')], [18, 72, 19])

    def test_original_gunner(self):
        """核对共用表、七种头顶图像和机械改良受益对象，避免把机械属性给持有者。"""
        m = OriginalGameWindows()
        for table in (0xd1fdac, 0xdd5824, 0xdd6744, 0xd2002c):
            self.assertEqual(m.read(table+0x50), 0x578f40)
        self.assertEqual(m.read(0xd2002c+4), 0x472ae0)
        self.assertEqual([m.read(0xfe818c+4*i) for i in range(3)], [1, 2, 30])
        for site, icon in ((0x719c98, 13), (0x719cd6, 14), (0x72893f, 35), (0x728953, 36)):
            self.assertEqual(m.read(site+3), icon)
        for site, icon in ((0x718e22, 50), (0x718f66, 51), (0x72889f, 19)):
            self.assertEqual(m.read(site) & 0xffff, icon << 8 | 0x6a)
        self.assertEqual([m.read(0xdd4d28+4*i) for i in range(11)],
                         [60002, 60003, 60004, *range(60013, 60019), 60025, 60041])

    def test_gallery_links(self):
        """逐行核查图鉴、证据链接和职业筛选，未实装技能的原版帧不计入项目已接入数。"""
        rows = TABLE.read_text().splitlines()[1:]
        rendered = re.findall(r'<tr data-job="(.*?)" data-type="(.*?)">(.*?)</tr>', skill_catalog())
        counts = {'有能力帧': 0, '无能力帧': 0, '未实装': 0}
        sources = {row.split('\t')[0] for row in (TABLE.parent/'status-icons.tsv').read_text().splitlines()
                   if '\t能力 ' in row}
        for row, (job, group, markup) in zip(rows, rendered, strict=True):
            label, _, name, state, frames, _, _, doc = row.split('\t')
            self.assertEqual(job, label)
            self.assertIn(name, markup)
            self.assertTrue((TABLE.parent/doc).is_file(), doc)
            self.assertEqual(state == '未实装', group == '未实装')
            counts[group] += 1
            links = re.findall(r'href="#frame-([0-9A-F]{2})"', markup)
            self.assertEqual(links, [] if frames == '无' else frames.split('、'))
            self.assertTrue(set(links) <= sources)
        self.assertEqual(counts, {'有能力帧': 31, '无能力帧': 59, '未实装': 19})


if __name__ == '__main__':
    if sys.argv[1:] == ['--write']:
        TABLE.write_text(inventory())
    else:
        unittest.main()
