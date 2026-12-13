"""导出 CNRDCursor 生命周期、基础帧、输入、空闲门及系统指针边界证据。"""
import hashlib
import json
from exe_disasm import ROOT,export


def main():
    """保留固定版本原地址与字节，素材清单继续指向已有的单 IMG 重打包资源。"""
    output=ROOT/'docs/resources/evidence/game-cursor-exe.json'
    export(ROOT/'raw-exe/DNF.exe',[(0x95673d,0x95678e),(0x957850,0x9578a2),
        (0x94f0cf,0x94f0f3),(0x954bb6,0x954bc8),(0xA6BA60,0xA6BB63),
        (0xA6BB70,0xA6BFF2),(0xA6C000,0xA6C1E7),(0xBCF6D3,0xBCF741),
        (0xBCF795,0xBCF7F2),(0xBCF120,0xBCF136),(0xBC9FF0,0xBCA082),
        (0x4016F0,0x401728)],output)
    record=json.loads(output.read_text(encoding='utf-8'))
    record['class']={'rtti_name_va':'0x0102BE28','type_descriptor':'0x0102BE20','vtable':'0x00EACA60','name':'CNRDCursor'}
    record['resources']={'native_image_manager_index':3,'binding_va':'0x00440526','path':'Sprite/Interface/Base.img','normal_frame':62,'left_down_frame':63,'manifest':'dnf-client/town-player-resources.json'}
    record['hashes']={name:hashlib.sha256((ROOT/name).read_bytes()).hexdigest() for name in ['dnf-client/town-player-resources.json','dnf-client/ImagePacks2/town_player_sprite_interface1.npk']}
    record['scope']='Base cursor only. Full native cursor procedures statically inspected; native idle/basic draw executed with clock/mode/graphics recording boundaries. Advanced object-hover, held-item, animated and private-store cursors not wired. No complete original-client acceptance claim.'
    output.write_text(json.dumps(record,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    print(json.dumps(dict(ranges=len(record['ranges']),resources=record['resources']),ensure_ascii=False))


if __name__=='__main__':
    main()
