"""用 Python 独立编码原生通知，验证物品、穿戴、属性、经验及会话所有者。"""
from pathlib import Path
import json
import struct
import subprocess
import tempfile
import unittest

ROOT=Path(__file__).resolve().parents[1]


def item(slot, item_id, additional=1, sockets=None):
    """明确写出二十一字节背包行，镶嵌长度只在用例指定时追加。"""
    row=struct.pack("<HIIBHBIBH",slot,item_id,additional,3,17,0,5,1,2)
    return row if sockets is None else row+struct.pack("<I",len(sockets))+sockets


def details(actor, hp, equipment=()):
    """独立写出 USERINFO1 属性段和单技能树尾部，保持穿戴行与背包行的区别。"""
    stats=struct.pack("<IIhhhh",hp,99,10,20,30,40)+bytes(83-16)
    result=bytes([1])+struct.pack("<HHII",1,actor,23,83)+stats+bytes([len(equipment)])
    for slot, item_id, sockets in equipment:
        result+=struct.pack("<BIIBH IIBH",slot,item_id,123,3,17,77,5,1,2)
        if slot<9:result+=struct.pack("<I",len(sockets))+sockets
    return result+bytes([2,1,3,2,5,0,0,0,0])


def identity(actor, level, growth):
    """独立构造 USERINFO0 单行含外观、宠物名和公会名的变长记录。"""
    def string(value):
        """按固定版本以字节长度写入角色资料中的字符串。"""
        return struct.pack('<I', len(value)) + value

    return (struct.pack('<H', actor) + string(b'Player') + bytes([0, growth, level, 0, 0, 0, 1])
            + struct.pack('<BIBII', 9, 27000, 0, 0, 0) + bytes(10) + string(b'pet')
            + bytes(11) + string(b'guild') + bytes(15) + bytes([1]) + bytes(4)
            + bytes([100]) + bytes(6))


class PlayerDataTests(unittest.TestCase):
    """只将已实现的通知边界作为验收，不声称装备结算或物品操作已经完成。"""
    @classmethod
    def setUpClass(cls):
        """构建实际协议消费者，后续期望字节均由 Python struct 构造。"""
        subprocess.run(["cargo","build","-q","-p","dnf-protocol","--example","player_data_probe","--locked","--target-dir","target/game-ui"],cwd=ROOT,check=True)

    def replay(self, packets=(), actor=7, typed=()):
        """在隔离临时目录执行协议回放并返回每个包后的缓存。"""
        source=dict(actor_id=actor,packets=[dict(opcode=opcode,body=list(body)) for opcode,body in packets],typed_inventory=typed)
        with tempfile.TemporaryDirectory() as folder:
            path=Path(folder)/"packets.json";path.write_text(json.dumps(source),encoding="utf-8")
            result=subprocess.run([str(ROOT/"target/game-ui/debug/examples/player_data_probe.exe"),str(path)],cwd=ROOT,capture_output=True,text=True,encoding="utf-8")
            self.assertEqual(result.returncode,0,result.stderr)
            return json.loads(result.stdout)

    def test_currency_zero_item_id_and_incremental_remove(self):
        """金币零号物品不能当空格删除；增量删除只影响指定槽。"""
        initial=b"\0"+struct.pack("<H",2)+item(0,0,456)+item(9,123)
        update=b"\0"+struct.pack("<H",1)+item(9,0xFFFFFFFF,0)
        records=self.replay([(13,initial),(14,update)])["records"]
        self.assertEqual(records[0]["encoded"],list(initial))
        self.assertEqual(records[-1]["data"]["inventory"]["spaces"]["0"]["0"]["additional"],456)
        self.assertNotIn("9",records[-1]["data"]["inventory"]["spaces"]["0"])

    def test_truncated_packet_is_atomic_and_cargo_header_is_contextual(self):
        """初始仓库有容量，增量没有；正文截断不能先清空已有缓存。"""
        initial=struct.pack("<BHH",2,72,1)+item(0,123)
        broken=struct.pack("<BHH",2,40,1)+item(0,456)[:-1]
        update=struct.pack("<BH",2,1)+item(1,456)
        records=self.replay([(13,initial),(13,broken),(14,update)])["records"]
        self.assertIsNotNone(records[1]["error"])
        self.assertEqual(records[0]["data"],records[1]["data"])
        self.assertEqual(records[2]["encoded"],list(update))
        self.assertEqual(records[2]["data"]["inventory"]["cargo_capacity"],72)

    def test_avatar_equipment_requires_explicit_item_type(self):
        """穿戴空间的装扮和普通装备混排时不能靠余量猜测可变长度镶嵌字段。"""
        packet=struct.pack("<BH",3,2)+item(0,123,sockets=bytes(range(30)))+item(9,456)
        result=self.replay([(14,packet)],typed=[dict(body=list(packet),avatars=[123])])
        self.assertIsNotNone(result["records"][0]["error"])
        self.assertEqual(result["typed"][0]["encoded"],list(packet))
        self.assertEqual(result["typed"][0]["packet"]["items"][1]["id"],456)

    def test_details_merge_by_actor_and_decode_native_tail(self):
        """其它角色更新不能覆盖本机角色，装扮穿戴行必须完整消费镶嵌与技能树尾部。"""
        own=details(7,111,[(0,123,bytes(range(30))),(9,456,b"")])
        other=details(8,222)
        records=self.replay([(2,own),(2,other)])["records"]
        self.assertEqual(records[0]["encoded"],list(own))
        self.assertEqual(records[1]["local"]["actor_id"],7)
        self.assertEqual(len(records[1]["data"]["details"]),2)
        self.assertEqual(records[1]["local"]["skills"],[[1,3],[2,5]])

    def test_progress_exact_native_size(self):
        """原进度只有一个 SP 字段；额外第二技能树正文必须拒绝。"""
        body=struct.pack("<BIIIHII",6,1234,9,11,37,456,12)
        records=self.replay([(37,body),(37,body+b"\0\0")])["records"]
        self.assertEqual(len(body),23)
        self.assertEqual(records[0]["encoded"],list(body))
        self.assertIsNotNone(records[1]["error"])
        self.assertEqual(records[0]["data"],records[1]["data"])

    def test_identity_and_progress_order(self):
        """按完整 ActorId 选取本机，远端、重复身份、非法成长及截断正文均不修改已有数据。"""
        own = identity(7, 18, 1)
        other = identity(263, 60, 4)
        initial = bytes([0, 2, 0]) + other + own
        single = bytes([0, 1, 0])
        progress = struct.pack('<BIIIHII', 19, 1234, 9, 11, 37, 456, 12)
        records = self.replay([(2, initial), (2, details(7, 123)), (2, single+other),
                               (2, initial[:-1]), (2, initial+bytes(1)), (2, bytes([0, 2, 0])+own+own),
                               (2, single+identity(7, 18, 5)), (37, bytes(23)), (37, progress),
                               (2, details(263, 1)), (2, single+identity(7, 60, 0x11)),
                               (2, details(7, 456)), (2, single+identity(7, 60, 0x11))])['records']
        self.assertEqual(records[0]['data']['current'], dict(actor_id=7, job=0, growth=1, level=18))
        for i in range(2, 8):
            self.assertEqual(records[i]['data'], records[1]['data'])
            self.assertEqual(records[i]['error'] is None, i == 2)
        self.assertEqual(records[8]['data']['current']['level'], 19)
        self.assertTrue(records[9]['data']['stats_outdated'])
        self.assertEqual(records[10]['data']['progress']['level'], 60)
        self.assertEqual(records[10]['data']['progress']['experience'], 1234)
        self.assertEqual(records[10]['data']['current']['growth'], 0x11)
        self.assertFalse(records[12]['data']['stats_outdated'])
        self.assertEqual(records[11]['data'], records[12]['data'])


if __name__=="__main__":
    unittest.main()
