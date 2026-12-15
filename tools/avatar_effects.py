"""由装扮脚本的实际引用收集展开动画附属 PTL、ANI、IMG 和声音。"""
from collections import defaultdict
import hashlib
import json
import posixpath
import re
from avatar_resources import Archive, ROOT, decode, parse, filename_key, read_index, maintenance, load_sources, write_exact
from audio_resources import build as audio


def build_effects(package):
    """同版本 EXE 4EBC7F 的 PTL 相对根为 character/，禁止用相似文件名替代。"""
    client = load_sources()['client']
    output = ROOT / 'dnf-client'
    archive = Archive.open(output / 'Script.pvf')
    sources = defaultdict(list)
    sounds = set()
    images = set()
    for folder in ('equipment', 'stackable'):
        listing = decode(archive.read(f'{folder}/{folder}.lst'))[1]
        for number, path in re.findall(r'(\d+)\s+`([^`]+)`', listing):
            raw = archive.read(folder+'/'+path.lower().replace('\\','/'))
            if b' avatar]`' not in raw and b'[avatar jewel]`' not in raw:
                continue
            text = re.sub(r'//[^\n]*|/\*.*?\*/','',decode(raw)[1],flags=re.S)
            sounds.update(re.findall(r'\[move wav\]\s+`([^`]+)`',text))
            if '[expand ani]' not in text:
                continue
            for block in re.findall(r'\[custom wav\](.*?)\[/custom wav\]',text,re.S):
                sounds.update(re.findall(r'`([^`]+)`',block))
            if re.search(r'\[int data\]\s+654321\b', text):
                name = re.search(r'\[string data\]\s+`([^`]+)`', text)[1]
                sources['character/'+name.lower()].append(int(number))
    missing = {}
    for path, ids in sorted(sources.items()):
        if path not in archive.by_path:
            missing[path]=ids
            continue
        text = decode(archive.read(path))[1]
        sounds.update(re.findall(r'\[start sound\]\s+`([^`]+)`',text))
        for name in re.findall(r'`([^`]+\.ani)`',text.lower()):
            ani = posixpath.normpath(posixpath.join(posixpath.dirname(path),name))
            for record in parse(archive.read(ani))['image_paths']:
                images.add('sprite/'+record['text'].lower())
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    packs = []
    remaining = images.copy()
    for path in sorted((client/'ImagePacks2').glob('*.npk')):
        with path.open('rb') as source:
            names = images.intersection(e['path'].lower() for e in read_index(source,path.stat().st_size,key))
        if not names:
            continue
        assert remaining.issuperset(names)
        remaining-=names
        data, plan=maintenance.rebuild(maintenance.read_bytes(path),key,include=names)
        dest='ImagePacks2/avatar_particle_'+path.name.lower()
        if package:
            write_exact(output/dest,data)
        with (output/dest).open('rb') as stream:
            assert hashlib.sha256(stream.read()).hexdigest()==plan['after']['sha256']
            stream.seek(0)
            assert {e['path'].lower() for e in read_index(stream,len(data),key)}==names
        packs.append(dict(output=dest,sha256=plan['after']['sha256'],entries=sorted(names)))
    assert not remaining, remaining
    audio(client,output,not package,avatar=sounds)
    audio(client,output,not package,emblem=True)
    manifest=dict(schema_version=1,packages=packs,sources=dict(sorted(sources.items())),missing=missing,sounds=sorted(sounds),files=[])
    if package:
        write_exact(output/'avatar-effects.json',(json.dumps(manifest,indent=2)+'\n').encode())
    assert manifest==json.loads((output/'avatar-effects.json').read_bytes())
    (ROOT/'docs/pvf-script/evidence/avatar-effects.json').write_text(json.dumps(manifest,indent=2)+'\n',encoding='utf-8')
    print('images',len(images),'missing',missing,'sounds',len(sounds))
