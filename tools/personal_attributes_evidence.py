"""导出个人信息三十项属性、滚动条、说明与共用绘制入口的同版本证据。"""
import hashlib
import json
import struct
from exe_disasm import ROOT,export,load_pe
from capstone import Cs,CS_ARCH_X86,CS_MODE_32


def main():
    """原数值链复用既有证据，仅补齐本轮入口、取值、几何及资源绑定。"""
    output=ROOT/'docs/resources/evidence/personal-attributes-exe.json'
    export(ROOT/'raw-exe/DNF.exe',[(0xa05c90,0xa05ed4),(0xa07430,0xa095fe),
        (0xa09b00,0xa0a45e),(0xa0a740,0xa0a79c),(0xa0b949,0xa0bb00),
        (0xa0c340,0xa0c444),(0xa52420,0xa52800),(0xa41240,0xa41480),
        (0x4bbfe0,0x4bc093),(0x4bce20,0x4bcf90),
        (0x4c44b0,0x4c45e0),(0x4c4650,0x4c47b0),(0x4c94b0,0x4c9590),
        (0x4ff0e0,0x4ff159),(0x46fd20,0x46fd53),(0x4cd300,0x4cd333),
        (0x4404e8,0x440600),(0xbba710,0xbba76a),(0xbc5700,0xbc57ef),
        (0x449f70,0x44a019)],output)
    record=json.loads(output.read_text(encoding='utf-8'))
    raw,_,_,offset=load_pe(ROOT/'raw-exe/DNF.exe');engine=Cs(CS_ARCH_X86,CS_MODE_32)
    ids=[]
    for address in struct.unpack_from('<30I',raw,offset(0xa05ed4)):
        op=list(engine.disasm_lite(raw[offset(address):offset(address)+5],address))[0]
        ids.append(int(op[3].split(', ')[1],16))
    language={int(key):value for line in (ROOT/'dnf-client/native/ui-numbered-zh.str').read_text(encoding='gbk').splitlines() if '>' in line for key,value in [line.split('>',1)] if key.isdigit()}
    record['description_ids']=ids
    record['description_strings']={str(key):language[key] for key in sorted(set(ids+[202,209]+list(range(0x53be,0x53c5))))}
    record['constants']={hex(address):struct.unpack_from('<f',raw,offset(address))[0] for address in [0xd2ae74,0xd1cae4,0xd1f8e0,0xd2eb04,0xd25658]}
    record['scroll']={'owner_offset':'0x128','position':[254,129],'size':[9,144],'track_height':118,'range_max':7,'rows':8,'columns':2,'up_frames':[16,17,18,19],'down_frames':[22,23,24,25],'track_frame':28,'thumb_frame':20,'hover_thumb_frame':21}
    record['help']={'callback':'0xA0C340','last_child_offset':'0x12C','consumer':'0xA09B00','common_draw':'0xA52420','background':'0xA41240','image_manager_index':16,'binding_call_va':'0x4405F6','path':'Sprite/Interface/Popup.img','first_frame':63,'frame_count':9,'column_width':12,'row_height':13,'border':5,'anchor_mode':2,'hover_size':[114,16],'anchor_offset':[60,0],'input_target':False}
    record['reused_evidence']={name:hashlib.sha256((ROOT/name).read_bytes()).hexdigest() for name in ['docs/resources/evidence/character-common-attributes-exe.json','docs/resources/evidence/game-ui-session-exe.json','docs/pvf-script/evidence/ui-controls-exe.json','dnf-client/Script.pvf','dnf-client/native/ui-numbered-zh.str','dnf-client/ui-resources.json']}
    record['scope']='Thirty display consumers, intrinsic attributes/current public property owner, two-column scroll and common help. Native A07430 executes with recorded CRT/graphics boundaries and empty equipment/appendages; nonzero armor compares native 936960 then 4BBFE0. Equipment/appendage source installation and complete original desktop/font parity are outside this evidence.'
    output.write_text(json.dumps(record,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    print(json.dumps(dict(ranges=len(record['ranges']),descriptions=len(ids)),ensure_ascii=False))


if __name__=='__main__':main()
