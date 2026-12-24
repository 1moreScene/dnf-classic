"""保存固定原 CNAdor2 入口、工厂域和隔离原指令输入输出；不把局部回归作为整类完成证明。"""
import hashlib
import json
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT=Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT/'tests'))
from exe_disasm import load_pe
import reference_ador_exe


def missing_original_samples():
    """复核原 XML 的唯一路径和所有原 SoundPacks 索引，不把名称相似的其它 WAV 当作替代。"""
    from version_manifest import load_sources
    from npk_img_probe import filename_key,read_index
    source=load_sources()['client']
    xml=(source/'audio.xml').read_bytes()
    assert xml==(ROOT/'dnf-client/audio.xml').read_bytes()
    ids={'EXPELLER_ALIVE_01','EXPELLER_ALIVE_02'}
    nodes={node.attrib['ID']:node for node in ET.fromstring(xml) if node.attrib.get('ID') in ids}
    key=filename_key(ROOT/'raw-exe/DNF.exe');entries=set();archives={}
    for path in sorted((source/'SoundPacks').glob('*.npk')):
        archives[path.relative_to(source).as_posix()]=hashlib.sha256(path.read_bytes()).hexdigest()
        with path.open('rb') as stream:
            entries.update(row['path'].replace('\\','/').lower() for row in read_index(stream,path.stat().st_size,key))
    records=[dict(id=id,path=nodes[id].attrib['FILE'].replace('\\','/').lower()) for id in sorted(ids)]
    assert all(record['path'] not in entries for record in records)
    return dict(audio_xml_sha256=hashlib.sha256(xml).hexdigest(),source_archives=archives,absent=records)


def collect():
    """按原字节散列明确区间，并固定记录计时器、基类与对象接口的替换边界。"""
    raw,_,_,offset=load_pe(ROOT/'raw-exe/DNF.exe')
    types=json.loads((ROOT/'docs/pvf-script/evidence/monster-native-types.json').read_text())
    members=[int(index) for index,row in types['monsters'].items() if '.?AVCNAdor2@@' in row['bases']]
    native=json.loads((ROOT/'docs/pvf-script/evidence/noirpera-native.json').read_text())
    assert native['passive_objects']['40008']['factory_descriptor']=='0x5ef810/1'
    ranges={f'{start:X}:{end:X}':hashlib.sha256(raw[offset(start):offset(end-1)+1]).hexdigest()
        for start,end in ((0x827B80,0x827C7C),(0x827690,0x8277EF),(0x824510,0x824560),
                         (0x825060,0x825190),(0x82C2D0,0x82C422),(0x82A810,0x82AA60),
                         (0xBEA000,0xBEA100),(0xBEBE50,0xBEBF0F),(0xBEAD70,0xBEAD8F),
                         (0xBE9DC0,0xBE9E08),(0xBEA420,0xBEA514),(0xBEA640,0xBEA951),
                         (0x5009D0,0x500A20),(0x501050,0x5010B0),(0x827800,0x827940),
                         (0x827940,0x827B74),(0x825080,0x825190),(0x501AA0,0x501C00),
                         (0x4C3370,0x4C34A0),(0x4C35D0,0x4C3700),(0x521B70,0x521C20),
                         (0x6C31C0,0x6C3680),(0x6C2300,0x6C2370),(0x872060,0x8722A0),
                         (0x6C3FD0,0x6C4338),(0x6C1360,0x6C13C5),(0x6C2370,0x6C245D),
                         (0x4FA8F0,0x4FAA40),(0x6185F0,0x61861F),(0x6186A0,0x6186D8),
                         (0x94478D,0x9447F6),(0x946C70,0x946CED),(0x6C1FD0,0x6C2166),
                         (0x50D820,0x50D911),(0x826E00,0x826EB6),(0x86FFB0,0x870168),(0x6C2460,0x6C24B0),(0x6C1410,0x6C1450))}
    return dict(exe_sha256=hashlib.sha256(raw).hexdigest(),pvf_sha256=types['pvf_sha256'],
        scope='原825060无诱饵分支、827B80更新含827690尾调用、824510接触门、82C2D0普通601/610来源装备；完整延时队列和对象登记派发；5009D0原进出攻击开关、501050→5086C0固定终点、827940通知与825080→501AA0→7E52C0→B48D40接收派发、4C3370/4C35D0命令图形坐标/注册；BEA000→BEBE50→BEAD70样本空句柄及BE9DC0重复登记分支。时钟、基类、资源缓存、RTTI/世界查询及图形/创建接口为显式外部输入；另执行872060选敌与6C34E0接触，附加管理器和RTTI为外部输入。另执行陨石、地火、生成器至4FA3A0和4FAB70入口，含真实4FA8F0，时钟、随机及粒子端口外置。946C70→6C1FD0保留真实时间比较与入参，+314和6BE920为外部接口。826E00保留BC7400和原色值，基类绘制、时钟、主动画及AD7F30为外部边界。未包含Ador诱饵、淡出或全部命中/绘制完成',
        ranges=ranges,registered_aliases=members,explosion_factory=native['passive_objects']['40008'],
        original_ai=reference_ador_exe.ai_modes(),original_updates=reference_ador_exe.updates(),
        original_contacts=reference_ador_exe.contacts(),original_birth=reference_ador_exe.birth_equipment(),
        original_timed_events=reference_ador_exe.timed_events(),
        original_audio_failure=reference_ador_exe.sound_sample_failure(),
        original_audio_registration=reference_ador_exe.audio_registration(),
        original_mode_attack_gates=reference_ador_exe.mode_attack_gates(),
        original_fixed_destination=reference_ador_exe.fixed_destination(),
        original_notifications=reference_ador_exe.notifications(),
        original_command_graphics=reference_ador_exe.command_graphics(),
        original_counter_receives=reference_ador_exe.counter_receives(),
        original_counter_updates=reference_ador_exe.counter_updates(),
        original_fireball_contacts=reference_ador_exe.fireball_contacts(),
        original_fireball_targets=reference_ador_exe.fireball_targets(),
        original_revenge=reference_ador_exe.revenge_attacks(),
        original_meteor=reference_ador_exe.meteor_chain(),
        original_frenzy_drawing=reference_ador_exe.frenzy_drawing(),
        original_cooldown=reference_ador_exe.cooldown_after_mode_change(),
        original_missing_samples=missing_original_samples())


def main():
    """写入可重复生成的正式证据，不修改任何原 EXE、PVF 或 NPK。"""
    report=collect()
    (ROOT/'docs/pvf-script/evidence/noirpera-ador.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n')
    print({name:len(value) for name,value in report.items() if name.startswith('original_')})


if __name__=='__main__':main()
