"""从同版本原包选择数字示例 IMG，追加独立 NPK，排除已停用的旧页签素材。"""
from __future__ import annotations
import argparse
import importlib.util
import json
import os
import tempfile
from pathlib import Path
from ui_resources import ROOT, EXE_HASH, NATIVE_IMAGES, MAINTENANCE_SCRIPT, sha, write_exact
from npk_img_probe import filename_key
from version_manifest import load_sources

IMAGES=NATIVE_IMAGES


def main():
    """核对既有素材来源后通过技能重打包，最后原子更新派生清单。"""
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--maintenance',type=Path,default=MAINTENANCE_SCRIPT)
    args=parser.parse_args();root=ROOT/'dnf-client';manifest=root/'ui-resources.json';previous=manifest.read_bytes();report=json.loads(previous)
    exe=ROOT/'raw-exe/DNF.exe'
    if sha(exe.read_bytes())!=EXE_HASH:raise ValueError('EXE version mismatch')
    source=load_sources()['client']/'ImagePacks2/sprite_interface.NPK';raw=source.read_bytes()
    hashes={p['source_sha256'] for p in report['packages'] if p['source']=='ImagePacks2/sprite_interface.NPK'}
    if hashes!={sha(raw)}:raise ValueError('source NPK differs from validated UI provenance')
    spec=importlib.util.spec_from_file_location('citris_npk_maintenance',args.maintenance)
    module=importlib.util.module_from_spec(spec);spec.loader.exec_module(module)
    packed,plan=module.rebuild(raw,filename_key(exe),include=IMAGES)
    old_name='ImagePacks2/ui_native_sprite_interface.npk'
    old_hash='2ba0c4eb70aba2740a44fcd0d89f4e242b9c548ac72c54cc96a52c349e3fbb51'
    old=root/old_name
    legacy=[p for p in report['packages'] if p['output']==old_name]
    if legacy:
        if len(legacy)!=1 or legacy[0]['sha256']!=old_hash or sha(old.read_bytes())!=old_hash:raise ValueError('legacy generated package changed; refusing replacement')
        report['packages']=[p for p in report['packages'] if p['output']!=old_name]
        report['image_candidates'].pop('sprite/interface/inventorytab.img',None)
    name='ImagePacks2/ui_native_numbers_sprite_interface.npk'
    package=dict(source='ImagePacks2/sprite_interface.NPK',output=name,source_sha256=sha(raw),sha256=sha(packed),bytes=len(packed),
                 entries=[v['after'] for v in plan['retained']],opaque_sha256=plan['opaque_sha256'])
    existing=[p for p in report['packages'] if p['output']==name]
    if existing and existing!=[package]:raise ValueError('existing native package metadata differs')
    if not existing:report['packages'].append(package)
    report['native_images']=dict(images=IMAGES,purpose='Real digit/separator example; CNTab uses existing WindowCommon frames, obsolete InventoryTab excluded')
    for entry in package['entries']:
        key=entry['path'].lower();start=entry['offset'];body=packed[start:start+entry['bytes']]
        record=dict(source=package['source'],sha256=sha(body),bytes=len(body))
        report['image_candidates'][key]=[record]
    write_exact(root/name,packed)
    current=(json.dumps(report,ensure_ascii=False,indent=2)+'\n').encode('utf-8')
    if current!=previous:
        with tempfile.NamedTemporaryFile(dir=root,prefix='ui-native-manifest-',suffix='.json',delete=False) as output:
            output.write(current);temporary=Path(output.name)
        if manifest.read_bytes()!=previous:
            temporary.unlink();raise ValueError('manifest changed during build')
        os.replace(temporary,manifest)
    # 仅删除已核对摘要的本次派生产物，固定路径必须位于工作区素材目录内。
    if old.exists():
        if root.resolve() not in old.resolve().parents or sha(old.read_bytes())!=old_hash:raise ValueError('legacy package path or hash changed')
        old.unlink()
    evidence=dict(exe_sha256=EXE_HASH,package=package,images=report['native_images'])
    (ROOT/'docs/resources/ui-native-assets.json').write_text(json.dumps(evidence,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    print(json.dumps(dict(images=len(IMAGES),bytes=len(packed),output=name),ensure_ascii=False))


if __name__=='__main__':main()
