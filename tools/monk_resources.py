"""在本地 Citris-60 核验蓝拳的技能、动作和依赖，增量打包所需的图像与音效。"""
import argparse
import fcntl
import posixpath
from gunner_common_evidence import ROOT, Archive, decode, json, load_pe, original_pvf, re, registry, sha
from gunner_skill_resources import (animation_sound_tags, audio, build, filename_key,
                                    hit_wav_tags, load_sources, parse, read_index)

SKILLS = (2,3,4,13,14,15,16,17,18,29,30,31,32,33,35,36,37,42,46,56,57,58,59,60,75,76,77,78,79,80,87,90,91)
IDS = (24002,24006,24007,24008,24024,24025)
MOTION = (0,2,3,10,12,13,15,17,18,19,20,21,22,27,28,39,40,41,42,43,44,48,49,50,51,52,59,60,61,62,63)
ATTACK = (0,1,*range(11,20),24,25,*range(30,39),*range(42,47),*range(53,58))
EFFECTS = ('battleauramastery','corkscrewmastery','hurricaneroll','gorgeouscombination','sidewind',
           'machinegunjab','heavenlycombination','shadowboxer','bigbangpunch','hurricaneofjudgement',
           'ducking','sway','choppinghammer','holycounter','willdriver','divinecrush','infighter')
SOUNDS = """PR_DRIVER WD_WEAPON PR_RETAKE PR_JATK_02 PUNCH5 PR_HURRICANE GC_03 PR_SBOXER
 S_BOXER_LOOP HOJ_LOOP HOJ_HIT R_GC_HIT BIGPUNCH_4SWING_GREAT BIGPUNCH_4SWING BIGPUNCH_SEFFECT
 R_PR_DDASH DDASH SWAY PR_DUPPER DUPPER PR_DBODY DBBLOW PR_DSTRAIGHT DSTRAIGHT PR_HC_PRAY
 PR_HC_ATK H_COUNTER GC_012 PR_COMB PR_HAMMER C_HAMMER R_HR_ATK HR_LAST_ATK HR_HURRICANE_LOOP
 HCOMBI_STRAIGHT PR_MJAP"""
RANGES = [(0x756E50,0x756EB5),(0x77D4A0,0x77D505),(0x5ABE00,0x5ABE7D),
          (0x5AC180,0x5AC3C5),(0x5AC9A0,0x5ACA99),(0x4BAB70,0x4BACBC),
          (0x5F9050,0x5F9150),(0x602F50,0x603010),(0x757410,0x7574B0),(0x75B440,0x75B5AD),
          (0x75BAD0,0x75BDD0),(0x75EA40,0x75EED0),(0x75F740,0x75FABC),(0x7614C8,0x7615FA),
          (0x76BF30,0x76BF8F),(0x77977F,0x7799D2),(0x8803D0,0x880545),(0xB2FA40,0xB2FB10),
          (0x756CE0,0x756E4A),(0x756F20,0x756F66),(0x75A6A6,0x75A763),(0x75AA30,0x75B190),
          (0x75C370,0x75CCCD),(0x75DA40,0x75DB50),(0x75EED0,0x75F220),(0x761950,0x761AC0),
          (0x762830,0x762DA2),(0x763077,0x763379),(0x763BA6,0x763C74),(0x764845,0x764B98),
          (0x767D50,0x767F49),(0x768540,0x768CD0),(0x769B84,0x76A1FE),(0x76CA65,0x76CEBB),
          (0x76E802,0x76EE52),(0x76F842,0x76FEC3),(0x770D8C,0x771506),(0x772471,0x7729F3),
          (0x77946C,0x77952C),(0x7799D2,0x779CA5),(0x77B770,0x77B7D3),
          # 穿脱、动作临时等级、圣职者常驻分派及技巧精通的解除和析构。正等级分支在 77977F 段。
          (0x4E8584,0x4E8594),(0x4E87A5,0x4E87B5),(0x756CC0,0x756CC5),(0x4F0E10,0x4F15A7),
          (0x46EAC0,0x46EACF),(0x4E7980,0x4E7A80),(0x4E9A1C,0x4E9A5C),(0x4E2F70,0x4E3148),
          (0x4E3E10,0x4E3E6D),(0x779560,0x77959A),(0x77A16F,0x77A17A),(0x759E2A,0x759E51),
          # CNChangeStatus 实际速度分派，增量落单精度后再累加，最后进入移动速度 getter。
          (0xD20194,0xD201E8),(0x473900,0x47393E),(0x5B0470,0x5B04E3),(0x5B1668,0x5B169C),
          (0x5B0D33,0x5B0E4D),(0x5B1649,0x5B1666),(0x46F2F0,0x46F362),
          (0x4C8EB0,0x4C8F20),(0x4C94B0,0x4C9516),(0xD161C0,0xD161C4),(0xD15FF4,0xD15FF8),
          # 学习、装入、刷新、清场与圣职者虚表。4E3E10 的正等级和撤销路径共用同一缓存。
          (0x415BA9,0x415D36),(0x4242C1,0x42439D),(0x428A3C,0x428C54),(0x4E4669,0x4E469B),
          (0xDF3C04,0xDF3C0C),(0xDF3C84,0xDF3C88),(0xDF3F0C,0xDF3F40),(0xDF4020,0xDF4024),
          (0x4DE8E0,0x4DE94B),(0x4F26A0,0x4F27BA),(0x7A6880,0x7A68D4),(0x7A69A0,0x7A69A7),
          # 30396 与技巧精通共用 +50、挂接、摘除、顺序遍历和组 3 的实际消费者。
          (0x6C7E20,0x6C7E9B),(0x6C7F90,0x6C804F),(0x4770B0,0x4770C5),(0xD20144,0xD20194),
          (0x5B5FC0,0x5B600B),(0x578F40,0x5790C9),(0x57A020,0x57A090),(0x57A640,0x57A690),
          (0x579D00,0x579E3A),(0x579E40,0x579EEC),(0xFD63D8,0xFD63DC),(0x471280,0x4712B5),
          (0x4CF6D0,0x4CF6FA),(0x4BFF90,0x4BFFAE),(0x4BDF40,0x4BE05D),(0x4BFD60,0x4BFF8B),
          (0x4C4AA0,0x4C5AD0),(0x4C5C50,0x4C5CC1),(0xA0A775,0xA0A796),(0xA087F3,0xA08853),
          (0x4B7056,0x4B709D),(0xD16E78,0xD16E7C),(0xD1F8E0,0xD1F8E4)]


def audit(source, local):
    """以原 LST、CHR 和状态分派定位技能及动作，逐项比对项目脚本。"""
    raw, _, _, offset = load_pe(ROOT/'raw-exe/DNF.exe')
    assert sha(raw) == '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a'
    names = dict(t.split('>',1) for t in (load_sources()['client']/'Strings/skill.txt').read_text('gbk').splitlines() if '>' in t)
    skills = []
    paths = {'skill/priestskill.lst','character/priest/priest.chr','data/skill/priest.sd'}
    for row in registry(source, 'skill/priestskill.lst'):
        if row['id'] not in SKILLS:
            continue
        text = decode(source.read(row['path']))[1]
        paths.add(row['path'])
        columns = {tag: list(map(int, values.split())) for tag,values in re.findall(
            r'\[((?:second )?growtype maximum level|skill fitness (?:second )?growtype|pre required skill)\]([\s\d]*)', text)}
        skills.append(dict(id=row['id'], name=names[re.search(r'\[name\]\s*<12::([^>]+)>',text)[1]], path=row['path'], columns=columns))
    assert len(skills)==len(SKILLS)
    chr_text = decode(source.read('character/priest/priest.chr'))[1]
    for key,ids in [('etc motion', MOTION), ('etc attack info', ATTACK)]:
        entries = re.findall(r'`([^`]+)`',chr_text.split('['+key+']')[1].split('[/')[0])
        paths.update('character/priest/'+entries[i].lower() for i in ids)
    paths.update('character/priest/animation/'+n+'.ani' for n in ('blast1','blast2'))
    paths.update(row['path'] for row in registry(source,'passiveobject/passiveobject.lst') if row['id'] in IDS)
    paths.update(p for p in source.by_path if p.startswith(('character/priest/effect/', 'passiveobject/character/priest/'))
                 and p.endswith(('.ani','.ptl','.atk')) and any(k in p for k in EFFECTS))
    # +4F8(1) 按地形走小型落地粒子，6A9602 的 24008 另取 DustMove。按 PTL 目录解析相对 ANI。
    paths.update('common/commoneffect/particle/'+n+'.ptl' for n in
                 ('dustmove','dustdownsmall','waterbubblesmall','snowdownsmall'))
    for particle in sorted(path for path in paths if path.endswith('.ptl')):
        text = decode(source.read(particle))[1].lower().replace(chr(92), '/')
        for relative in re.findall(r'`([^`]+[.]ani)`', text):
            paths.add(posixpath.normpath(posixpath.join(posixpath.dirname(particle), relative)))
    images = set()
    records = []
    for path in sorted(paths):
        data = source.read(path)
        assert local.read(path) == data, path
        records.append(dict(path=path, sha256=sha(data), bytes=len(data)))
        if path.endswith('.ani'):
            for image in parse(data)['image_paths']:
                name = image['text'].lower().replace('\\','/')
                if name and '%' not in name:
                    images.add(name if name.startswith('sprite/') else 'sprite/'+name)
    sounds = animation_sound_tags(source,(p for p in paths if p.endswith('.ani')))
    sounds.update(hit_wav_tags(source,(p for p in paths if p.endswith('.atk'))))
    sounds.update(SOUNDS.split())
    # 面板与挂接回归只需原始脚本摘要，独立于需要重打资源的角色物件。
    order = {}
    for path in ('skill/priest/technicalmastery.skl', 'equipment/character/priest/avatar/coat/asht_rdopen.equ',
                 'passiveobject/monster/drake/slower.obj'):
        data = source.read(path)
        assert data == local.read(path), path
        order[path] = sha(data)
    evidence = dict(exe=sha(raw), pvf=sha(source.data), local=sha(local.data), order=order,
                    ranges={f'{a:X}..{b:X}':sha(raw[offset(a):offset(b)]) for a,b in RANGES},
                    skills=skills, objects=IDS, motions=MOTION, attacks=ATTACK, images=sorted(images), sounds=sorted(sounds))
    return evidence,records


def main():
    """按当前目录去重，仅在构建时加锁重读并合并实际使用的 NPK 和音效索引。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build',action='store_true')
    parser.add_argument('--evidence',action='store_true')
    options = parser.parse_args()
    client,output=load_sources()['client'],ROOT/'dnf-client'
    evidence,records=audit(original_pvf(),Archive.open(output/'Script.pvf'))
    if options.evidence:
        (ROOT/'docs/pvf-script/evidence/monk.json').write_text(json.dumps(evidence,ensure_ascii=False,indent=2)+'\n')
    prepare(client,output,options.build,evidence,records)


def prepare(client, output, publish=True, evidence=None, records=None):
    """供角色技能资源全量重建工具调用，按传入客户端和目标目录读取数据。"""
    if evidence is None:
        evidence,records=audit(Archive.open(client/'Script.pvf'),Archive.open(output/'Script.pvf'))
    images=set(evidence['images'])
    key=filename_key(ROOT/'raw-exe/DNF.exe')
    (ROOT/'artifacts').mkdir(exist_ok=True)
    with (ROOT/'artifacts/priest-parallel.lock').open('a') as lock:
        fcntl.flock(lock,fcntl.LOCK_EX)
        for pack in (output/'ImagePacks2').glob('*.npk'):
            if not pack.name.startswith('priest_monk_'):
                with pack.open('rb') as f:
                    images.difference_update(e['path'].lower() for e in read_index(f,pack.stat().st_size,key))
        print(len(evidence['skills']),len(records),len(images),len(evidence['sounds']))
        if publish:
            build(client, output, images, 'priest_monk-resources.json', records, 'priest_monk',
                  refresh_manifest=True, extend_packages=True)
            audio(client,output,False,refresh_manifest=True,breakables=set(evidence['sounds']),breakable_group='priest_monk')


if __name__=='__main__':
    main()
