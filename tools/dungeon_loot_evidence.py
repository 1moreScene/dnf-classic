"""固定同版地面物品、分配窗口、动作和分账的代码区间及参考服来源。"""
import json
import sys
from breakable_evidence import digest, load_pe, ROOT, load_sources

OUTPUT = ROOT / 'docs/resources/evidence/dungeon-loot.json'
RANGES = [
    (0x42CF43, 0x42D04F, '死亡通知和物品创建'),
    (0x511230, 0x511410, '逐项计算方位及抛落'),
    (0x4A1AB0, 0x4A1BB3, '地面图和画布中心'),
    (0x44EE77, 0x44EEA8, 'FieldItemParticle.ptl 注册'),
    (0x4A1D80, 0x4A20F4, '抛落、声音、粒子坐标和计时'),
    (0xCF81C0, 0xCF820A, '拾取区间初值'),
    (0x51C0D0, 0x51C1AD, '平面范围'),
    (0x51C9F0, 0x51CAA0, '候选、距离与最小值'),
    (0x4DA6B0, 0x4DA719, '候选更新'),
    (0x4EDD81, 0x4EDDD1, '普通攻击请求状态 13'),
    (0x4E91ED, 0x4E92CC, '角色动作和控制端提交'),
    (0x4EDA8C, 0x4EDAB1, '动作结束请求站立'),
    (0x488210, 0x48853D, '稀有度、分配窗口和命令 46'),
    (0x9D0B70, 0x9D1245, 'CNRDItemRoutingConfirmWindow 创建、绘制、三个按钮和提交'),
    (0x42D4A5, 0x42DEB6, '通知 39 分账与骰子'),
    (0x4EF8A0, 0x4EFCB8, '骰子两层 ANI 和本地声音'),
    (0x44B8A0, 0x44BCB0, '金币与物品词条及角色动画分派'),
    (0x4EFCC0, 0x4F0490, '金币数值拼图、居中、跟随及位移'),
    (0x4F0800, 0x4F09ED, '拾取图标、延时、插值、跟随及音效'),
    (0x4087E0, 0x408820, '描边参数写入'),
    (0x59DE80, 0x59DEB8, '物品创建入口'),
    (0x5956A0, 0x5957DB, '物品编号 0 和金币构造'),
    (0x596CF0, 0x596D29, '物品构造跳转表'),
    (0x48CB90, 0x48CBE6, '金币实例和虚表 D20DDC'),
    (0xD20DDC, 0xD20E20, '金币实例虚函数表'),
    (0x47CFB0, 0x47D0DA, '金额分段选择落地帧和音效'),
    (0x48BE20, 0x48BF3B, '图像记录、声音及数量访问'),
    (0x405010, 0x405065, '对象初始普通层'),
    (0x408490, 0x4084C3, '普通层深度键'),
    (0x4A1690, 0x4A17E8, '拾取动画实例'),
    (0x51E5E0, 0x51E6CA, '重新登记所属层'),
    (0x51F090, 0x51F1FB, '普通插入和跟随对象相对插入'),
    (0x51C210, 0x51C2EF, '普通层深度排序'),
    (0x51C590, 0x51C63A, '逐层绘制'),
    (0x54ECF0, 0x54EF75, '底层、普通层及覆盖层顺序'),
    (0xA53AB0, 0xA53B05, '界面名称框绘制入口'),
    (0x4A7067, 0x4A71E1, '轮廓八方向偏移'),
    (0xA52780, 0xA529AE, '场景物品名称、金币和数量格式'),
    (0xA52420, 0xA5277A, '文字测量与对齐'),
    (0xA41240, 0xA41430, 'Popup 的普通及选中边框'),
    (0x4A1BC0, 0x4A1BF4, '地面物品类型与选中位'),
    (0x4A20F4, 0x4A228D, '落地后时钟与重定位'),
    (0x54F252, 0x54F706, '方向、角色及物品位置与过门时钟'),
    (0x54F994, 0x54F9A8, '过门状态跳转表'),
    (0x48FE10, 0x48FF45, '过门方向与命令 48'),
]
FILES = ['Rules/Dungeon/DropAndLootRules.cs', 'Handlers/Dungeon/CombatHandler.cs',
         'Handlers/Dungeon/DungeonRoomsHandler.cs', 'Services/GameServices.cs',
         'Handlers/PartyPvp/PartyPickupHandlers.cs', 'Handlers/Items/InventoryHandlers.cs',
         'Data/Dungeon/CharacterStore.PartyAndPvp.cs', 'Session/Core/SessionContracts.cs']


def collect():
    """只读取本机同源文件。区间按虚拟地址记录，末端不包含在摘要中。"""
    sources = load_sources()
    server = sources['server']
    if not (server / 'src/Citris60.Server' / FILES[0]).is_file():
        server = sources['client'].parents[1] / 'Citris60-Server'
    raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    pvf = digest((ROOT / 'dnf-client/Script.pvf').read_bytes())
    assert digest(raw) == '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a'
    assert pvf == '5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230'
    return dict(exe_sha256=digest(raw), pvf_sha256=pvf, pvf_version=50325,
                ranges=[dict(start=hex(a), end_exclusive=hex(b), consumer=what,
                             sha256=digest(raw[offset(a):offset(b)])) for a,b,what in RANGES],
                server_sha256={path:digest((server/'src/Citris60.Server'/path).read_bytes()) for path in FILES})


if __name__ == '__main__':
    result = collect()
    if '--check' in sys.argv:
        assert result == json.loads(OUTPUT.read_bytes())
    else:
        OUTPUT.write_text(json.dumps(result, ensure_ascii=False, indent=2) + chr(10), encoding='utf8')
