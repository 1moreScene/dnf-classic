"""按 4B8D00、9EC630 和 4406D7 的资源引用收集职业变化窗口及城镇效果。"""
import posixpath
import re
import sys
from character_resources import ROOT, build, load_sources, sha
from audio_resources import build as build_audio
from exe_disasm import load_pe

sys.path.insert(0, str(ROOT/'tests'))
from reference_ani import parse
from reference_pvf import Archive


def prepare():
    """只打包两套职业图和三条粒子脚本实际使用的图像及音效。"""
    source = load_sources()['client']
    output = ROOT/'dnf-client'
    pvf = Archive.open(output/'Script.pvf')
    raw, _, _, offset = load_pe(ROOT/'raw-exe/DNF.exe')

    def wide(address):
        """读取固定映像中的资源路径和音效键。"""
        i = offset(address)
        return raw[i:i+180].decode('utf-16le', 'ignore').split(chr(0))[0]

    images = {wide(0xd1a600).lower(), 'sprite/'+wide(0xeb5aa8).lower()}
    scripts = set()
    for n in range(1, 4):
        ptl = (wide(0xd24888) % n).lower()
        scripts.add(ptl)
        for path in re.findall(r'\x60([^\x60]+\.ani)\x60', pvf.read(ptl).decode('cp949'), re.I):
            ani = posixpath.normpath(posixpath.dirname(ptl)+'/'+path.lower())
            scripts.add(ani)
            for image in parse(pvf.read(ani))['image_paths']:
                images.add('sprite/'+image['text'].lower())
    assert len(scripts) == 6
    build(source, output, images, 'class-change-resources.json',
          [dict(path=p, sha256=sha(pvf.read(p))) for p in sorted(scripts)], 'class_change')
    build_audio(source, output, False, breakables={wide(0xd2486c)}, breakable_group='class-change')


if __name__ == '__main__':
    prepare()
