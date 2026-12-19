"""核对本地 EXE 的转职资源入口，只重打包这些 EQU、PTL 和附加 ANI 引用的 IMG。"""
import json
import posixpath
import re
import sys
from character_resources import ROOT, build, load_sources, sha
from exe_disasm import load_pe

sys.path.insert(0, str(ROOT / 'tests'))
from reference_ani import parse
from reference_pvf import Archive


def prepare():
    """按映像内原始路径读取资源，校验所有转职层、动作和粒子子动画。"""
    raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    output = ROOT / 'dnf-client'
    pvf = Archive.open(output / 'Script.pvf')
    scripts, images = set(), set()
    entries = {}
    for address in (
        0xd27ba0, 0xd27b48, 0xd27af8, 0xd27aa8, 0xd27a48, 0xd279f8, 0xd279a8,
        0xd27958, 0xd27910, 0xd278c0, 0xd27870, 0xd27820, 0xd277d0,
        0xd29598, 0xd29538, 0xd29478, 0xd29418,
        0xdd5180, 0xdd5118, 0xdd50a8, 0xdd5038, 0xde3ea8, 0xde3f78, 0xde3f08,
    ):
        start = offset(address)
        path = raw[start:start+256].decode('utf-16le', 'ignore').split('\0')[0].lower()
        if path.endswith('.equ'):
            path = 'equipment/' + path
        entries[hex(address)] = path
        scripts.add(path)
        if path.endswith('.ani'):
            continue
        text = pvf.read(path).decode('cp949').lower()
        folder = posixpath.dirname(path)
        if path.endswith('.ptl'):
            for ani in re.findall(r'`([^`]+\.ani)`', text):
                scripts.add(posixpath.normpath(folder + '/' + ani))
        else:
            for part, lay in re.findall(r'\[layer variation\]\s+\d+\s+`([^`]+)`\s+<include>\s+`([^`]+)`', text):
                scripts.add(lay)
                for motion in re.findall(r'`([^`]+\.ani)`', pvf.read(lay).decode('cp949').lower()):
                    scripts.add(folder + '/' + motion.replace('%s', part))
    for path in sorted(scripts):
        if path.endswith('.ani'):
            for image in parse(pvf.read(path))['image_paths']:
                images.add('sprite/' + image['text'].lower().replace('\\', '/'))
    build(load_sources()['client'], output, images, 'career-resources.json',
          [dict(path=p, sha256=sha(pvf.read(p))) for p in sorted(scripts)], 'career', refresh_manifest=True)
    ranges = [(0x424884, 0x4248aa), (0x4e4be0, 0x4e4d29), (0x4dcad0, 0x4dcbc8),
              (0x4b35d0, 0x4b369b), (0x4b9f94, 0x4b9fca), (0x4b7a54, 0x4b7db1),
              (0x4f24fe, 0x4f26a0), (0x4eb8f0, 0x4ebbf2), (0x4b7137, 0x4b7293),
              (0x4ece60, 0x4ecf82), (0x4b69a0, 0x4b6aec), (0x6fe9f0, 0x6fec7b),
              (0x757630, 0x757998), (0x4b898f, 0x4b89b7), (0x4c9fa9, 0x4c9fda),
              (0x4b13e0, 0x4b14b0), (0x8dbd39, 0x8dbdc0), (0x423b0e, 0x423b70),
              (0x43fb80, 0x43fb9f), (0x43fe20, 0x43fe52)]
    evidence = dict(exe_sha256=sha(raw), pvf_sha256=sha(pvf.data), paths=entries,
                    ranges={f'{a:X}..{b:X}': sha(raw[offset(a):offset(b)]) for a, b in ranges},
                    scripts=len(scripts), images=len(images))
    (ROOT/'docs/resources/evidence/career.json').write_text(
        json.dumps(evidence, indent=2, ensure_ascii=False)+'\n', 'utf8')
    print(len(scripts), len(images))


if __name__ == '__main__':
    prepare()
