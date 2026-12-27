"""从本地原版映像按已核实的尾跳边界重新导出霸体换房函数。保留旧导出和所有既有摘要。"""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
REFERENCE = ROOT / 'docs/pvf-script/evidence'


def export(headless):
    """用独立 Ghidra 工程生成完整的 18 个入口，全部校验成功后才保存 LF 文本。"""
    old = json.loads((REFERENCE / 'super-armor-lifecycle.json').read_bytes())
    entry = json.loads((REFERENCE / 'super-armor-room-entry.json').read_bytes())
    image = ROOT / 'raw-exe/DNF.exe'
    if not (hashlib.sha256(image.read_bytes()).hexdigest() == old['exe_sha256'] == entry['exe_sha256']):
        raise ValueError('客户端版本不同')
    hashes = dict(old['room_function_sources'])
    hashes.update({key: v['decompiled_lf_sha256'] for key, v in entry['functions'].items()})
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        seeds = folder / 'seeds.txt'
        seeds.write_text(''.join(key + '\n' for key in hashes), encoding='ascii')
        subprocess.run([str(headless), str(folder), 'ArmorRoom', '-import', str(image), '-noanalysis',
                        '-scriptPath', str(ROOT / 'tools'), '-postScript', 'NoirperaDecompile.java',
                        str(seeds), str(folder / 'c')], check=True, cwd=ROOT)
        texts = {}
        for key, expected in hashes.items():
            text = (folder / 'c' / f'{key}.c').read_bytes().replace(b'\r\n', b'\n')
            if hashlib.sha256(text).hexdigest() != expected:
                raise ValueError(f'{key} 的导出摘要与记录不符')
            texts[key] = text
    target = ROOT / 'artifacts/noirpera/native/room'
    target.mkdir(exist_ok=True, parents=True)
    for key, text in texts.items():
        (target / f'{key}.c').write_bytes(text)
    print('分入口导出核验通过', len(texts))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('analyze_headless', type=Path, help='Ghidra 12.2 的 support/analyzeHeadless 或 .bat 路径')
    export(parser.parse_args().analyze_headless.resolve(strict=True))
