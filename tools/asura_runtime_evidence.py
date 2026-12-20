"""记录阿修罗共用机制核对过的程序区间、脚本和实际挂载的素材清单。"""
import argparse
import json
from swordman_evidence import ROOT, EXE_HASH, Archive, load_pe, sha

OUT = ROOT / 'docs/pvf-script/evidence/asura-runtime-exe.json'
RANGES = {
    'charge': (0x78af7f, 0x78b202), 'interpolate': (0x4a2510, 0x4a2566),
    'mask': (0x4a4b30, 0x4a4b76), 'reset': (0x4a24b0, 0x4a2506),
    'apply': (0x4a6e70, 0x4a7150), 'animation': (0xad79d0, 0xad7a40),
    'input47': (0x78d2ff, 0x78d4ea), 'cast47': (0x79e94a, 0x79eaf7),
    'cancel47': (0x7931dc, 0x793233), 'grant': (0x7829c0, 0x782b00),
    'grant58': (0x79772b, 0x7978fd), 'grant50': (0x799bf9, 0x799c19),
    'mark': (0x5ca470, 0x5cb620), 'input52': (0x790dd8, 0x790ea9),
    'start52': (0x7924f6, 0x7926df), 'area': (0x5c2540, 0x5c34c0),
    'stack': (0x578030, 0x5781f3), 'continuous': (0x5aee75, 0x5aef40),
    'maintain': (0x4e2e40, 0x4e2f70), 'register': (0x4ea190, 0x4ea230),
    'end': (0x77d450, 0x77d499), 'guard': (0x784d5d, 0x785135),
    'hit53': (0x786390, 0x78666a), 'mind53': (0x7819b0, 0x781d20),
    'fade': (0x77dfdd, 0x77e0a0), 'input2': (0x79031d, 0x790440),
    'cast2': (0x79afc1, 0x79b180), 'launch': (0x78b6f4, 0x78ba12),
    'bead': (0x5fcd60, 0x5fd300), 'table': (0xd7571c, 0xd75aa0),
    'particle': (0x523177, 0x52345e), 'canMove': (0x4f81e0, 0x4f8315),
    'room': (0x51c640, 0x51c720), 'pass': (0x4fba80, 0x4fbc00),
    'floor': (0x4905e0, 0x4908a0), 'act': (0x4f9130, 0x4f91c9),
    'control': (0x4a8e70, 0x4a8e8f), 'collision': (0x4ab330, 0x4ab75a),
    'destroy': (0x4aba40, 0x4abb20), 'send17': (0x4a5dd0, 0x4a5e5b),
    'receive17': (0x9459a1, 0x945a80), 'receive15': (0x944cee, 0x944e50),
}


def build():
    """每个程序区间为左闭右开。NPK 由文件本身计算散列，ANI 直接从 PVF 读取。"""
    raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    if sha(raw) != EXE_HASH:
        raise ValueError('DNF.exe 版本与原地址不符')
    root = ROOT / 'dnf-client'
    pvf = Archive.open(root / 'Script.pvf')
    scripts = ['character/swordman/particle/reflectguardbead.ptl']
    packages = {}
    for group in ['reflectguard', 'wavemark']:
        manifest = json.loads((root / f'{group}-resources.json').read_bytes())
        for p in manifest['packages']:
            packages[p['output']] = sha((root / p['output']).read_bytes())
            if packages[p['output']] != p['sha256']:
                raise ValueError(p['output'])
        scripts.extend(p['path'] for p in manifest['scripts'])
    scripts.extend(p for p in pvf.by_path if p.endswith('.ptl') and
                   p.startswith('character/swordman/effect/particle/dotarea'))
    return dict(exe_sha256=EXE_HASH, version=pvf.version, pvf_sha256=sha((root / 'Script.pvf').read_bytes()),
                packages=packages, scripts={p: sha(pvf.read(p)) for p in sorted(set(scripts))},
                ranges={k: [hex(a), hex(b), sha(raw[offset(a):offset(b)])] for k, (a, b) in RANGES.items()})


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--check', action='store_true')
    evidence = build()
    if parser.parse_args().check:
        if evidence != json.loads(OUT.read_bytes()):
            raise SystemExit('源文件与记录不一致')
    else:
        OUT.write_bytes((json.dumps(evidence, ensure_ascii=False, indent=2) + '\n').encode())
