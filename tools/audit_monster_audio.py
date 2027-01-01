"""只读核对 Citris-60 登记怪物、动作、物件的声音及气泡，保留每个声明来源。"""
from collections import Counter, defaultdict
import csv
from functools import cache
import hashlib
import json
import re
import struct

from audio_resources import ROOT, Archive, load_sources, registered_tags, native_monster_tags
from audit_death_actions import registry, relative, placements
from npk_img_probe import filename_key, read_index
from reference_ani import parse
from monster_apc_resources import mounted_names
from test_pvf import TOKEN_RE

CLIENT = ROOT / 'dnf-client'
OUT = ROOT / 'artifacts/monster-audio'
MOB_SOUND = {'[ambient sound]', '[appear sound]', '[attack sound]', '[damage sound]', '[die sound]'}
ACT_SOUND = {'[SOUND]': 2, '[SOUND PROBABILITY]': 3, '[sound]': 2}
FRAME_SPEECH = '[SPEECH]'


def digest(raw):
    """记录正文摘要，区分名称相同和实际内容相同。"""
    return hashlib.sha256(raw).hexdigest()


def norm(name):
    """使用既有音效和 PVF 的路径规范，不更改音效标签的大小写或空格。"""
    return name.replace('\\', '/').lower()


def table(name, fields, rows):
    """使用 UTF-8 保存清单，同一路径复用时列出全部登记编号。"""
    with (OUT / name).open('w', encoding='utf-8-sig', newline='') as stream:
        writer = csv.writer(stream, delimiter='\t', lineterminator='\n')
        writer.writerow(fields.split())
        writer.writerows(rows)


def join(values):
    """稳定输出互异的编号或标签。"""
    return ','.join(map(str, sorted(set(values))))


def inventory(root, key, packages):
    """逐一读取实际 NPK 的索引与样本正文。安装包额外验证运行时所需的摘要。"""
    files = defaultdict(dict)
    for path, expected in sorted(packages.items()):
        pack = root / path
        if expected and digest(pack.read_bytes()) != expected:
            raise ValueError(f'声音包校验失败 {path}')
        with pack.open('rb') as stream:
            for row in read_index(stream, pack.stat().st_size, key):
                stream.seek(row['offset'])
                data = stream.read(row['bytes'])
                files[norm(row['path'])][path] = digest(data)
    return files


class Sounds:
    """从 database.rs 的加载列表推导可用音效，递归保留 RANDOM 和 GROUP 的每条分支。"""

    def __init__(self, src):
        """原 XML 首条同名记录生效，安装端有标签和有样本分开检查。"""
        xml = (src / 'audio.xml').read_bytes()
        if xml != (CLIENT / 'audio.xml').read_bytes():
            raise ValueError('原版和安装目录 audio.xml 不一致')
        self.db = registered_tags(xml)
        self.selected, self.absent, self.overrides = set(), set(), {}
        manifests = mounted_names()
        packs = {}
        for name in manifests:
            if not (CLIENT / name).exists():
                raise ValueError(f'缺清单 {name}')
            data = json.loads((CLIENT / name).read_bytes())
            if data['database']['sha256'] != digest(xml):
                raise ValueError(f'清单引用其它 audio.xml {name}')
            self.selected.update(data['tags'])
            self.absent.update(data.get('missing_roots', ()))
            self.overrides.update(data.get('sample_overrides', {}))
            for record in data['packages']:
                if record['path'] in packs:
                    raise ValueError(f'重复挂载 {record["path"]}')
                packs[record['path']] = record['sha256']
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        originals = {p.relative_to(src).as_posix(): None for p in (src / 'SoundPacks').iterdir()
                     if p.suffix.lower() == '.npk'}
        self.original = inventory(src, key, originals)
        self.local = inventory(CLIENT, key, packs)
        if any(len(paths) != 1 for paths in self.local.values()):
            raise ValueError('安装目录有重复挂载的样本路径')
        self.stats = dict(xml=digest(xml), manifests=len(manifests), source_packs=len(originals),
                          mounted_packs=len(packs), source_files=len(self.original),
                          mounted_files=len(self.local), selected=len(self.selected),
                          different_files=sorted(p for p in self.local
                            if not set(self.local[p].values()) & set(self.original.get(p, {}).values())))

    def branches(self, tag, chain=()):
        """不存在的子标签和原档缺声均记录原问题，不能用相似文件名替代。"""
        if tag in chain:
            raise ValueError(f'声音循环引用 {chain} {tag}')
        chain = (*chain, tag)
        if tag not in self.db:
            yield chain, '', '原XML缺标签'
            return
        node = self.db[tag]
        if node.tag in ('RANDOM', 'GROUP'):
            if not len(node):
                yield chain, '', '原XML空组'
            for child in node:
                yield from self.branches(child.attrib['TAG'], chain)
            return
        if node.tag not in ('EFFECT', 'AMBIENT'):
            raise ValueError(f'需另查类型 {node.tag} {chain}')
        path = norm(node.attrib['FILE'])
        local = self.overrides.get(path, path)
        if path not in self.original:
            state = '原包缺文件'
        elif any(item not in self.selected for item in chain):
            state = '项目缺标签' if local in self.local else '项目缺标签及文件'
        elif local not in self.local:
            state = '项目缺文件'
        elif not set(self.original[path].values()) & set(self.local[local].values()):
            state = '项目正文不一致'
        else:
            state = '完整'
        yield chain, path, state

    @cache
    def status(self, tag):
        """按全部可选分支汇总，保留完整分支与缺失分支共存的情况。"""
        return join(status for _, _, status in self.branches(tag))


def fields(text):
    """沿用独立脚本词法器，保留引号内子键、大小写以及声明行号，排除注释。"""
    result = []
    line = 1
    for token in TOKEN_RE.finditer(text):
        if token.lastgroup == 'tag':
            result.append((token[0], line, []))
        elif result and token.lastgroup not in ('ws', 'line', 'block'):
            result[-1][2].append(token[0].strip('`'))
        line += token[0].count('\n')
    return result


def locations(pvf):
    """地图只作为复测位置线索。未摆放模板仍检查脚本和资源。"""
    found = defaultdict(set)
    for mid, path in registry(pvf, 'map').items():
        if path.endswith('.map'):
            for kind, number in placements(pvf.read(path).decode('cp949', 'replace')):
                if kind == 'monster':
                    found[number].add(mid)
    return found


class Scripts:
    """沿各 MOB 展开动作、装备层、投掷和 ACT 创建的物件。召唤怪物按自身编号统计。"""

    def __init__(self, src):
        """以原版为主表，安装版逐脚本核对。"""
        self.src = src
        self.pvf, self.local = (Archive.open(root / 'Script.pvf') for root in (src, CLIENT))
        self.monsters = registry(self.pvf, 'monster')
        self.objects = registry(self.pvf, 'passiveobject')
        self.maps = locations(self.pvf)
        self.paths = defaultdict(set)
        self.names, self.tags, self.speech = {}, defaultdict(list), defaultdict(list)
        self.lengths, self.base = {}, {}
        self.gaps, self.errors, self.incomplete = set(), {}, []
        self.checked = set()
        self.tables = {int(i): norm(p).split('/')[-1].replace('.kor.str', '.txt')
                       for i, p in re.findall(r'(\d+)\s+`([^`]+)`', self.read('string.lst').decode('cp949'))}
        self.checked_strings = {}
        for kind in ('monster', 'passiveobject'):
            self.read(f'{kind}/{kind}.lst')
        self.layers = defaultdict(set)
        code = (ROOT / 'crates/game/src/dungeon/battle/monster_equipment.rs').read_text()
        for ids, group in re.findall(r'(?ms)^ +([0-9 |]+) => &\[(.*?)^ +\],', code):
            for index in ids.split('|'):
                self.layers[int(index)].update('equipment/' + p for p in re.findall(r'"([^"]+\.equ)"', group))

    def read(self, path):
        """只比较参与本次扫描的脚本，允许宽屏版 PVF 中另有场景修订。"""
        raw = self.pvf.read(path)
        if raw != self.local.read(path):
            raise ValueError(f'安装脚本与原档不同 {path}')
        self.checked.add(path)
        return raw

    @cache
    def strings(self, number):
        """按 string.lst 找到两端同名中文表并使用区分大小写的原键。"""
        path = 'Strings/' + self.tables[number]
        raw = (self.src / path).read_bytes()
        if raw != (CLIENT / path).read_bytes():
            raise ValueError(f'安装词条与原档不同 {path}')
        self.checked_strings[path] = digest(raw)
        return dict(s.split('>', 1) for s in raw.decode('gb18030').splitlines()
                    if not s.startswith('//') and '>' in s)

    def lookup(self, value):
        """缺键、空行和非引用的直接文本分别处理。"""
        match = re.fullmatch(r'<(\d+)::(.*)>', value)
        if match:
            return self.strings(int(match[1])).get(match[2])
        return value

    def resolve(self, path, name):
        """先相对于引用者，后查 PVF 根；EQU 按装备根目录。"""
        file = relative(path, name)
        if norm(name).endswith('.equ'):
            file = 'equipment/' + norm(name)
        if file in self.pvf.by_path:
            return file
        if norm(name) in self.pvf.by_path:
            return norm(name)
        self.gaps.add((path, file))
        return None

    @cache
    def visit(self, path):
        """检查一份文件的直接声明，缓存依赖边，避免互相引用造成递归。"""
        raw = self.read(path)
        if path.endswith('.ani'):
            try:
                frames = parse(raw)['frames']
            except (ValueError, struct.error) as exc:
                self.errors[path] = str(exc)
                return set()
            self.lengths[path] = len(frames)
            for frame, row in enumerate(frames):
                for p in row['parameters']:
                    if p['code'] == 16:
                        self.tags[path].append(('[PLAY SOUND]', hex(p['offset']),
                                                p['value']['value']['text'], frame, ''))
            return set()
        doc = fields(raw.decode('cp949', 'replace'))
        edges = set()
        create, previous = False, None
        for tag, line, vals in doc:
            if tag == '[name]' and vals and path.endswith('.mob'):
                self.names[path] = self.lookup(vals[0]) or vals[0]
            for name in vals:
                if norm(name).endswith(('.act', '.ani', '.ptl', '.atk', '.equ', '.ai')):
                    child = self.resolve(path, name)
                    if child:
                        edges.add(child)
                        if tag == '[BASE ANI]':
                            self.base.setdefault(path, child)
            if tag == '[CREATE PASSIVEOBJECT]':
                create = True
            if tag == '[/CREATE PASSIVEOBJECT]':
                create = False
            if create and tag == '[INDEX]':
                edges.update(self.object(path, int(n)) for n in vals)
            if create and tag in ('[RANDOM]', '[RANDOM SELECT]') and previous == '[INDEX]':
                ids = [int(n) for n in vals]
                if tag == '[RANDOM]':
                    ids = range(min(ids), max(ids) + 1)
                edges.update(self.object(path, n) for n in ids)
            previous = tag
            if tag in MOB_SOUND | {'[hit wav]', '[create sound]', '[start sound]'}:
                self.tags[path].append((tag, line, vals[0], '', ''))
            elif tag == '[throw attack]':
                for key, val in zip(vals, vals[1:]):
                    if key == '[throw sound]':
                        self.tags[path].append((key, line, val, '', ''))
                    if key == '[passive object index]':
                        edges.add(self.object(path, int(val)))
            elif tag == '[sound category]':
                for i, item in enumerate(vals):
                    if item.startswith('[') and i + 2 >= len(vals):
                        self.incomplete.append((path, line, tag, vals[i:]))
                    elif item.startswith('['):
                        self.tags[path].append((tag + item, line, vals[i+1], '', vals[i+2]))
            elif tag in ACT_SOUND or tag in (FRAME_SPEECH, '[speech on situation]'):
                width = ACT_SOUND.get(tag, 3)
                if len(vals) % width:
                    self.incomplete.append((path, line, tag, vals[len(vals)//width*width:]))
                for start in range(0, len(vals) - width + 1, width):
                    row = vals[start:start + width]
                    if tag == '[speech on situation]':
                        self.speech[path].append((row[0], line, row[1], '', row[2]))
                    elif tag == FRAME_SPEECH:
                        self.speech[path].append((tag, line, row[0], int(row[1]), row[2]))
                    else:
                        self.tags[path].append((tag, line, row[0], int(row[1]), row[2] if width == 3 else 100))
            elif tag in ('[SAY SPEECH]', '[SAY SPEECH WITH POSITION]', '[say speech]'):
                self.speech[path].append((tag, line, vals[0], '', ' '.join(vals[1:])))
        return edges - {None}

    def object(self, path, number):
        """缺少的物件只列在依赖缺口，不能推断其声音。"""
        if number not in self.objects:
            self.gaps.add((path, f'passiveobject.lst/{number}'))
            return None
        return self.objects[number]

    def walk(self):
        """共享动作关联所有使用者，同时保留每个编号单独的可追溯性。"""
        for index, path in sorted(self.monsters.items()):
            todo = [path, *self.layers[index]]
            while todo:
                owner = todo.pop()
                if index in self.paths[owner]:
                    continue
                self.paths[owner].add(index)
                todo.extend(self.visit(owner))

    def frame_check(self, owner, frame):
        """只比较 ACT 主体总帧数，不把有效帧视为已运行。"""
        if frame == '' or not owner.endswith('.act'):
            return ''
        count = self.lengths.get(self.base.get(owner))
        if count is None:
            return '主体未核'
        if not 0 <= frame < count:
            return f'越界/共{count}帧'
        return ''



def records(name):
    """按各专项证据的列名读取，编号在各自命名空间内关联。"""
    with (OUT / name).open(encoding='utf-8-sig', newline='') as stream:
        return list(csv.DictReader(stream, delimiter='\t'))


def summarize(db, tags):
    """根标签按问题类型去重。同一组可同时存在原版缺项和有效样本。"""
    return dict(roots=len(tags), states=Counter(db.status(tag) for tag in tags),
                project=sorted(tag for tag in tags if '项目' in db.status(tag)),
                original=sorted(tag for tag in tags if '原' in db.status(tag)),
                samples=sorted({path for tag in tags for _, path, state in db.branches(tag)
                                if '项目' in state and path not in db.local}))


def speech_requests():
    """用编号、原调用点和台词下标关联逐项复核记录。旧表的判断仅描述排查起点。"""
    evidence = ROOT / 'docs/pvf-script/evidence/monster-speech-repairs.tsv'
    def key(row):
        """保留负下标及同一回调内的不同候选。"""
        return row['ID'], row['地址'], row['下标']

    review = {}
    for row in records(evidence):
        if key(row) in review or row['处理'] not in ('已接入', '待核实', '待接入'):
            raise ValueError(f'重复或未知的发言核对结果 {key(row)}')
        review[key(row)] = row
    rows = records('speech/missing.tsv') + records('speech/extra.tsv')
    for row in rows:
        result = review.pop(key(row), None)
        if result is None:
            row.update(处理='待核实', 代码='', 验证='未找到对应核对记录')
            continue
        if result['台词组'] != row['台词组']:
            raise ValueError(f'原台词组变动，请复核 {key(row)}')
        row.update({name: result[name] for name in ('处理', '代码', '验证', '声音标签')})
    if review:
        raise ValueError(f'核对记录缺原调用点 {list(review)[:5]}')
    header = 'ID 事件 地址 台词组 声音标签 处理 代码 验证 名称 RTTI 回调 下标 词条 正文'
    table('speech/status.tsv', header, ([r[k] for k in header.split()] for r in rows))
    return rows


def animation_requests():
    """分开记录怪物本体及末动作对象的 ANI 消费入口。静态接入不代表实际选招或没有跳帧。"""
    src = ROOT / 'crates/game/src'
    battle = (src / 'dungeon/battle.rs').read_text()
    passive = (src / 'passive_object.rs').read_text()
    body = battle.partition('fn play_frame_sounds(')[2].partition('\n    }')[0]
    actor = ('m.play_frame_sounds(player)' in battle and 'self.animation' in body
             and 'self.attached' in body and 'animation.take_frame_sound()' in body
             and 'self.ai_sound.play(tag)' in body)
    graphic = (actor and 'self.objects.effects' in body and 'effect.animation' in body
               and 'effect.attached' in body and 'Command::MotionSound(-1' in body)
    last = 'object.animation_sounds()' in passive and 'animation.take_frame_sound()' in passive
    consumers = {'last action': ('末动作对象', last), 'native graphic': ('独立图形', graphic),
                 'native attachment': ('原生附层', actor)}
    rows = records('soundflow/ani.tsv')
    for row in rows:
        row['入口'], found = consumers.get(row['field'], ('怪物', actor))
        row['处理'] = '已接入' if found else '待核实'
    header = 'id mob field act layer ani frame tag 入口 处理'
    table('soundflow/ani-status.tsv', header, ([r[k] for k in header.split()] for r in rows))
    return rows


def constructor_requests():
    """依据构造链末次有效写入重算槽表，校验生成的 Rust 正文。前序被覆盖项只作溯源。"""
    from monster_audio import OUTPUT, generate, read_slots
    slots = read_slots()
    if generate(slots) != OUTPUT.read_text(encoding='utf-8'):
        raise ValueError('原生怪物声音表不一致，请核对 tools/monster_audio.py --check')
    rows = [(i, slot, addr, tag, '构造表') for i, data in sorted(slots.items())
            for slot, (tag, addr) in data.items()]
    for r in records('soundflow/native.tsv'):
        if r['slot'] == '4498C0' and r['status'] == 'direct':
            rows.append((int(r['id']), r['slot'], r['site'], r['tag'], '房间循环声'))
    table('soundflow/constructor-status.tsv', 'id slot site tag 入口', rows)
    return rows


def runtime_tags(db):
    """补查地下城代码引用的 XML 标签和已知原档缺项。只记录代码位置，不由文件名反推怪物编号。"""
    candidates = {tag for tag, node in db.db.items()
                  if node.tag in ('RANDOM', 'GROUP', 'EFFECT', 'AMBIENT')} | db.absent
    sites = defaultdict(set)
    for path in sorted((ROOT / 'crates/game/src/dungeon').rglob('*.rs')):
        if 'tests' in path.parts or path.name.endswith('test.rs') or path.name == 'constructor.rs':
            continue
        for number, line in enumerate(path.read_text(encoding='utf-8').splitlines(), 1):
            for tag in re.findall(r'"([^"]+)"', line.partition('//')[0]):
                if tag in candidates:
                    sites[tag].add(f'{path.relative_to(ROOT).as_posix()}:{number}')
    table('runtime-sounds.tsv', '声音标签 代码位置', ((tag, join(paths)) for tag, paths in sorted(sites.items())))
    return sites


def write_audit(s, db):
    """分开汇总脚本声明、原生构造、虚表候选和已核实的发言调用。"""
    per_id = defaultdict(lambda: defaultdict(set))
    tag_sources = defaultdict(set)
    claims, lines = [], []
    for path, owners in sorted(s.paths.items()):
        sounds = s.tags.get(path, [])
        for tag, line, sound, frame, detail in sounds:
            if not sound:
                continue
            tag_sources[sound].add('脚本')
            for i in owners:
                per_id[i]['脚本'].add(sound)
            claims.append((join(owners), path, line, tag, sound, db.status(sound), frame, detail,
                           s.frame_check(path, frame)))
        for tag, line, key, frame, detail in s.speech.get(path, []):
            value = s.lookup(key)
            same = {a for _, _, a, f, _ in sounds if frame != '' and f == frame and a}
            for i in owners:
                per_id[i]['台词'].add((path, key))
                if not value or not value.strip():
                    per_id[i]['缺词'].add(key)
            lines.append((join(owners), path, line, tag, key, frame, detail, join(same),
                          '缺词' if value is None else '空正文' if not value.strip() else '有正文',
                          s.frame_check(path, frame), value))
    table('script-sounds.tsv', '登记ID 脚本 行或偏移 标签 声音 分支状态 帧 参数 帧检查', claims)
    table('script-speech.tsv', '登记ID 脚本 行 标签 词条 帧 参数 同帧声音候选 词条状态 帧检查 正文', lines)
    table('dependencies.tsv', '登记ID 脚本 说明', (
        [(join(s.paths[owner]), owner, target) for owner, target in sorted(s.gaps)] +
        [(join(s.paths[p]), p, error) for p,error in sorted(s.errors.items())] +
        [(join(s.paths[p]), p, f'{n} 行 {t} 残缺 {v}') for p,n,t,v in s.incomplete]))
    table('unregistered.tsv', '未登记MOB', ((p,) for p in sorted(
        {p for p in s.pvf.by_path if p.endswith('.mob')} - set(s.monsters.values()))))
    for tag in native_monster_tags():
        tag_sources[tag].add('原生资源清单')
    constructors = constructor_requests()
    for i, _, _, tag, _ in constructors:
        tag_sources[tag].add('构造')
        per_id[i]['构造'].add(tag)
    for row in records('soundflow/native.tsv'):
        if row['status'] == 'other':
            tag_sources[row['tag']].add('构造待定')
            per_id[int(row['id'])]['构造待定'].add(row['tag'])
    for row in records('callbacks.tsv'):
        tag = row['声音标签']
        tag_sources[tag].add('虚表候选')
        for i in map(int, row['登记ID'].split(',')):
            per_id[i]['虚表候选'].add(tag)
    animations = animation_requests()
    for row in animations:
        tag_sources[row['tag']].add('动画帧音')
        d = per_id[int(row['id'])]
        d['动画帧音'].add(row['tag'])
        if row['处理'] != '已接入':
            d['帧声待核'].add(row['tag'])
    requests = speech_requests()
    pending = [r for r in requests if r['处理'] == '待接入']
    missing = [r for r in pending if r['台词组'].startswith('24 ')]
    extra = [r for r in pending if not r['台词组'].startswith('24 ')]
    for row in requests:
        i = int(row['ID'])
        if row['处理'] != '待接入':
            per_id[i]['发言' + row['处理']].add(row['地址'])
        elif row['台词组'].startswith('24 '):
            per_id[i]['漏气泡'].add(int(row['下标']))
        else:
            per_id[i]['额外发言'].add(row['台词组'])
        for tag in row['声音标签'].split(','):
            if tag:
                per_id[i]['并发'].add(tag)
                tag_sources[tag].add('原生发言同分支')
    for row in records('apc/sounds.tsv'):
        tag_sources[row['tag']].add('APC')
    for tag in runtime_tags(db):
        tag_sources[tag].add('地下城代码')
    table('audio-branches.tsv', '根标签 来源 路径 分支状态 声音文件 原包 挂载包 未挂载标签', (
        (root, join(sources), ' → '.join(chain), status, path,
         join(db.original.get(path, {})), join(db.local.get(path, {})),
         join(t for t in chain if t not in db.selected))
        for root, sources in sorted(tag_sources.items()) for chain, path, status in db.branches(root)))
    groups = ['脚本', '构造', '虚表候选', '原生发言同分支', '原生资源清单', '构造待定', '动画帧音', 'APC', '地下城代码']
    summary = {group: summarize(db, {tag for tag, uses in tag_sources.items() if group in uses})
               for group in groups}
    summary['声音'] = db.stats
    summary['脚本范围'] = dict(exe=digest((ROOT/'raw-exe/DNF.exe').read_bytes()),
                          pvf=digest(s.pvf.data), local_pvf=digest(s.local.data),
                          strings=s.checked_strings, registered=len(s.monsters), maps=len(s.maps),
                          verified=len(s.checked), files=Counter(p.split('.')[-1] for p in s.paths),
                          gaps=len(s.gaps), errors=s.errors, incomplete=s.incomplete,
                          empty=sum(not t for rows in s.tags.values() for _,_,t,_,_ in rows))
    summary['声明'] = dict(sounds=len(claims), sound_states=Counter(r[5] for r in claims),
                       speech=len(lines), speech_states=Counter(r[8] for r in lines),
                       speech_types=Counter(r[3] for r in lines),
                       sound_frames=Counter(r[-1] for r in claims if r[-1]),
                       speech_frames=Counter(r[9] for r in lines if r[9]),
                       same_frame=sum(bool(r[7]) for r in lines),
                       same_frame_project=sum(any('项目' in db.status(t) for t in r[7].split(','))
                                              for r in lines if r[7]),
                       missing_requests=len(missing), sites=len({r['地址'] for r in missing}),
                       extra_requests=len(extra), affected=len({r['ID'] for r in pending}),
                       speech_status=Counter(r['处理'] for r in requests),
                       speech_ids={status: len({r['ID'] for r in requests if r['处理'] == status})
                                   for status in ('已接入', '待核实', '待接入')},
                       ani_status=Counter(r['入口'] + r['处理'] for r in animations),
                       constructor_status=Counter(r[-1] for r in constructors))
    details, counts = [], Counter()
    for i, path in sorted(s.monsters.items()):
        d = per_id[i]
        for group in ('脚本', '构造', '虚表候选', '并发', '动画帧音'):
            for category in ('项目', '原'):
                d[category+group] = {tag for tag in d[group] if category in db.status(tag)}
        counts.update(k for k, v in d.items() if v)
        details.append((i, s.names.get(path, ''), path, join(s.maps[i]), len(d['脚本']), len(d['台词']),
                        join(d['项目脚本']), join(d['原脚本']), join(d['缺词']), join(d['漏气泡']),
                        join(d['并发']), join(d['项目并发']), join(d['帧声待核']),
                        join(d['项目构造']), join(d['原构造']), join(d['项目虚表候选']),
                        join(d['构造']), join(d['额外发言']), join(d['动画帧音']), join(d['项目动画帧音']),
                        join(d['发言已接入']), join(d['发言待核实'])))
    table('monsters.tsv', 'ID 名称 MOB MAP 脚本声音数 台词文件与键组合数 项目缺声音声明 原档声音缺项 缺词 缺气泡第24组下标 '
          '同分支声音 项目缺同分支声音 ANI帧音待核 项目缺构造声音 原档构造缺项 项目缺回调声音候选 构造声音 缺额外发言组 '
          'ANI帧音 项目缺ANI声音 发言已接入地址 发言待核实地址', details)
    summary['涉及ID'] = counts
    summary['交集'] = dict(script_or_ctor=sum(bool(r[6] or r[13]) for r in details),
                          script_or_ctor_or_callback=sum(bool(r[6] or r[13] or r[15]) for r in details),
                          script_or_ctor_or_ani=sum(bool(r[6] or r[13] or r[19]) for r in details))
    (OUT / 'summary.json').write_text(json.dumps(summary, ensure_ascii=False, indent=2)+'\n')
    for k, v in summary.items():
        print(k, {a:b for a,b in v.items() if a not in ('project', 'original', 'samples')})


def main():
    """从原档及专项结果生成总表。默认重跑各专项，已有同一工作区结果可单独更新汇总。"""
    import argparse
    import subprocess
    import sys
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--reuse', action='store_true', help='使用已有的专项 TSV，仅重算脚本和声音核对')
    args = parser.parse_args()
    OUT.mkdir(exist_ok=True, parents=True)
    if not args.reuse:
        for script in ('audit_monster_audio_ctor', 'audit_monster_audio_callbacks', 'audit_monster_audio_ani',
                       'audit_monster_speech', 'audit_apc_speech'):
            subprocess.run([sys.executable, ROOT / 'tools' / (script + '.py')], cwd=ROOT, check=True)
    src = load_sources()['client']
    db = Sounds(src)
    s = Scripts(src)
    s.walk()
    write_audit(s, db)


if __name__ == '__main__':
    main()
