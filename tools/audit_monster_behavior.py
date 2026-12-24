"""离线逐条核对 Citris-60 怪物工厂、MOB 声明及源码中待核实的分派点。"""
from collections import defaultdict, Counter
from pathlib import Path
import csv
import io
import json
import re
import struct

from monster_native_types import collect, source, ROOT
from exe_disasm import load_pe
from audit_death_actions import registry
from reference_pvf import Archive
from test_pvf import TOKEN_RE

OUT = ROOT / 'docs/pvf-script/evidence'
GAME = ROOT / 'crates/game/src'
SLOTS = (0x194, 0x238, 0x268, 0x274, 0x278, 0x594, 0x598, 0x5E0, 0x60C, 0x61C, 0x638, 0x6B4, 0x6E0, 0x6E4)


def table(header, rows):
    """输出稳定的制表符清单，避免路径中空格影响解析。"""
    data = io.StringIO()
    writer = csv.writer(data, delimiter='\t', lineterminator='\n')
    writer.writerow(header)
    writer.writerows([v if v != '' else '-' for v in row] for row in rows)
    return data.getvalue()


def declarations(raw):
    """沿用独立词法验证器，反引号内的子键不登记为根标签。"""
    result = defaultdict(list)
    key = ''
    cursor = 0
    for token in TOKEN_RE.finditer(raw.decode('cp949', 'replace')):
        if token.start() != cursor:
            raise ValueError('MOB token gap')
        cursor = token.end()
        if token.lastgroup == 'tag':
            key = token.group()
            if not key.startswith('[/'):
                result[key].append([])
        elif token.lastgroup in ('atom','quoted') and key in result:
            result[key][-1].append(token.group().strip('`'))
    return result


def production(path):
    """去掉独立测试模块和内联的测试函数。保留同一文件后半段的生产代码和行号。"""
    module = path.parent.with_suffix('.rs')
    if not module.exists():
        module = path.parent/'mod.rs'
    if module.exists() and re.search(r'#\[cfg\(test\)\]\s*(?:pub\s+)?mod\s+' + re.escape(path.stem) + r'\s*;', module.read_text()):
        return ''
    return re.sub(r'(?ms)^([ \t]*)#\[(?:cfg\(test\)|test)\]\s*(?:#\[[^\]]+\]\s*)*(?:pub\s+)?(?:mod|fn)\s+\w+[^;{]*\{.*?^\1\}',
                  lambda m: '\n' * m[0].count('\n'), path.read_text())


def references():
    """仅索引原文，区分读取器与可能的消费者。字符串同名不等于相同数据流。"""
    refs = defaultdict(set)
    branches = []
    for path in sorted((ROOT/'crates').glob('*/src/**/*.rs')):
        if 'tests' in path.parts or path.stem.endswith(('test','tests')):
            continue
        text = production(path)
        name = str(path.relative_to(ROOT/'crates'))
        monster = name.startswith(('game/src/dungeon/battle','pvf/src/monster'))
        function = ''
        if not monster and 'monster_index' not in text and 'native_rtti::' not in text and 'mob.' not in text:
            continue
        for line_no, line in enumerate(text.splitlines(), 1):
            code = line.split('//',1)[0].strip()
            if not code:
                continue
            if match := re.search(r'\bfn (\w+)',code):
                function = match[1]
            for tag in re.findall(r'"(\[[^"\]]+\])"',code):
                refs[tag].add(name.removeprefix('game/src/dungeon/').removeprefix('pvf/src/'))
            if ('monster_index' in code or 'native_rtti::' in code
                or monster and re.search(r'\b(?:match|matches!\()\s*\(?(?:id|index|template)\b|\b(?:id|index|template)\s*[!=]=\s*\d',code)):
                branches.append((name,line_no,function,code))
    return refs, branches


def audit():
    """每次实际执行工厂。现存证据与同版映像不符时停止，不把旧表当成新的分派证据。"""
    report = collect()
    if json.loads(json.dumps(report)) != json.loads((OUT/'monster-native-types.json').read_text()):
        raise ValueError('monster factory changed')
    if source(report) != (GAME/'passive_object/native_rtti/factory.rs').read_text():
        raise ValueError('native_rtti factory out of date')
    pvf = Archive.open(ROOT/'dnf-client/Script.pvf')
    paths = registry(pvf,'monster')
    raw, _, _, offset = load_pe(ROOT/'raw-exe/DNF.exe')
    docs = {path: declarations(pvf.read(path)) for path in sorted(pvf.by_path) if path.endswith('.mob')}
    siblings = defaultdict(list)
    for index,row in report['monsters'].items():
        siblings[row['vtable']].append(index)
    rows = []
    for i,p in sorted(paths.items()):
        entry = report['monsters'][i]
        v = entry['vtable']
        methods = [f'{struct.unpack_from("<I",raw,offset(int(v,16)+s))[0]:X}' for s in SLOTS]
        doc = docs[p]
        counts = Counter(Path(name).suffix.lower() for groups in doc.values() for group in groups for name in group)
        rows.append((i,p,entry['type'][4:-2],entry['constructor'],v,*methods,len(siblings[v]),
                     entry.get('factory_site',''),entry.get('awake',''),
                     *(counts[x] for x in ('.ai','.act','.ani','.atk','.ptl')),
                     sum((len(group) + 11) // 12 for group in doc.get('[attack kind]', ())),
                     *(str(doc[tag][-1][0]) if tag in doc and doc[tag][-1] else ''
                       for tag in ('[warlike]', '[overhead gauge type]', '[targeting downed]')),
                     ' '.join(t for t in doc if t.endswith(' attack]') or 'super' in t or t in
                              ('[ready action]','[reflection object]','[targeting bonus]','[is grabable]','[flying mark]','[is on the object]'))))
    refs, branches = references()
    tags = []
    for tag in sorted({t for doc in docs.values() for t in doc}):
        hits = [i for i,p in sorted(paths.items()) if tag in docs[p]]
        tags.append((tag,sum(len(d.get(tag,())) for d in docs.values()),sum(tag in d for d in docs.values()),
                     len(hits),','.join(str(i) for i in hits) if len(hits)<=40 else '',
                     ' '.join(sorted(refs[tag]))))
    return {
        'monster-behavior.tsv':table(('MOB','PVF','RTTI','构造','虚表',*(f'+{s:X}' for s in SLOTS),
                                     '同虚表数','食尸鬼工厂调用点','已起身','AI','ACT','ANI','ATK','PTL','攻击表行数','[warlike]','[overhead gauge type]','[targeting downed]','特殊声明'),rows),
        'monster-fields.tsv':table(('标签','声明次数','文件数','登记数','编号（至多40个时列出）','源码字面引用（不证明消费）'),tags),
        'monster-branches.tsv':table(('源码','行','函数','分派候选（含非分支引用）'),branches),
    }


if __name__ == '__main__':
    for file, data in audit().items():
        (OUT/file).write_text(data)
        print(file,len(data.splitlines())-1)
