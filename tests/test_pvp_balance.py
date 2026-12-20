"""普通决斗场的原指令、实际房间表现与双端结算。"""
import os
import struct
import unittest
from pathlib import Path
from unittest.mock import patch

import test_pvp
from reference_pvf import Archive
from test_character_skills import ROOT, run

from reference_skill_exe import OriginalSkills
from unicorn.x86_const import UC_X86_REG_EIP
from reference_attributes_exe import OriginalAttributes, FIELDS


def install_table(x,rows):
    """隔离频道判定，向普通频道表写入原 ETC 行。"""
    for fun in (0x440150,0x4401b0,0x4401d0):
        x.cpu.mem_write(fun,bytes.fromhex('31c0 c3'))
    def row(at,items):
        """复用测试环境 438B60 的单精度读取约定。"""
        for i,v in enumerate(items):
            x.cpu.mem_write(at+8*i,struct.pack('<f',v))
    x.write_vector(0x1163d54,rows,104,row)


def attribute_values(x,raw,rows,level,mode_entry):
    """保留 4DE3C0 和 4BDF40 的指令，只提供频道、登记表和基础属性副本。"""
    x.initial({},raw=raw+bytes(4))
    x.protect(0x20b6018,4)
    x.protect(x.attributes,level)
    # OriginalAttributes 初始化时将场景判定替换成了固定的零。在此恢复原入口。
    x.cpu.mem_write(0x441a70,mode_entry)
    x.cpu.ctl_remove_cache(0x441a70,0x441aa0)
    install_table(x,rows)
    x.call(0x4de3c0,[0],x.actor)
    result=[x.call(0x402180,[],x.actor+0x524+f[3]) for f in FIELDS[:6]]
    for i,n in enumerate(result[2:]):
        x.protect(x.actor+0xabc+i*16,n)
    x.cpu.mem_write(0x4c4aa0,bytes.fromhex('c20400'))
    x.write_i(0x20b6030,0x20b9000)
    x.write_i(0x20ba00c,level)
    x.cpu.mem_write(0x578520,bytes.fromhex('8b442404 c70000a00b02 c20800'))
    x.call(0x4bdf40,[0],x.actor)
    return result[:2]+[x.call(0x402180,[],x.actor+0xabc+i*16) for i in range(4)]


def native(x,rows,rate,values,level,rank,category,cap,maximum,req,step):
    """按原等级表内存布局执行普通频道的 562760 和 B1AF30。"""
    x.reset()
    x.write_i(0x108bdd8,x.actor)
    x.protect(x.actor+0x18,4)
    for field,value in ((0x20,maximum),(0x38,req),(0x40,step),(0x178,cap),(0x31c,rank)):
        x.protect(x.skill+field,value)
    for fun in (0x43fbb0,0x442220):
        x.cpu.mem_write(fun,bytes.fromhex('31c0 c3'))
    x.write_i(0x108d90c,1)
    x.cpu.mem_write(0x108d904,struct.pack('<f',.5))
    x.cpu.mem_write(0xfd28e8,struct.pack('<f',rate))
    install_table(x,rows)
    x.write_vector(x.skill+0x23c,[values],16,lambda at,vs:x.write_vector(at,vs,8,x.protect))
    result=x.call(0x562760,[0,rank,0,level,level,category])
    assert x.cpu.reg_read(UC_X86_REG_EIP)==x.stop
    return result


class SkillBalance(unittest.TestCase):
    """同一文件分别通过独立脚本读取、原始机器码和游戏技能消费者。"""

    def test_original_attributes(self):
        """使用非满体力和带十分位的网络字段对照 HP、MP 与四维，覆盖表的两端和基准等级。"""
        p=Archive.open(ROOT/'dnf-client/Script.pvf')
        etc=p.read('etc/etcparameter.etc').decode('cp949')
        v=list(map(float,etc.split('[PVP equalization]')[1].split('[/PVP equalization]')[0].split()))
        rows=[v[i:i+13] for i in range(0,len(v),13)]
        raw=struct.pack('<II4H',2001,1509,134,219,345,687)+bytes(66)+bytes([12])
        levels=[1,2,14,28,45,59,60,99]
        entry=bytes(OriginalSkills().cpu.mem_read(0x441a70,6))
        expected=[attribute_values(OriginalAttributes(),raw,rows,l,entry) for l in levels]
        actual,=run([dict(kind='pvp_attributes',raw=list(raw),levels=levels)])
        self.assertEqual(expected,actual)

    def test_original_damage_columns(self):
        """包括空 PvP 声明、非空覆盖、觉醒上限和超过可学等级的装备加级。"""
        p=Archive.open(ROOT/'dnf-client/Script.pvf')
        read=lambda name:p.read(name).decode('utf8','replace')
        etc=read('etc/etcparameter.etc')
        v=list(map(float,etc.split('[PVP equalization]')[1].split('[/PVP equalization]')[0].split()))
        rows=[v[i:i+13] for i in range(0,len(v),13)]
        rate=float(etc.split('[PVP skill damage equalization rate]')[1].split()[0])
        x=OriginalSkills()
        cases=[]
        expected=[]
        for name in ['upperslash','momentaryslash','hundredsword','outragebreak','rapidmoveslash']:
            path='skill/swordman/'+name+'.skl'
            raw=read(path)
            dungeon=raw.split('[dungeon]')[1].split('[/dungeon]')[0]
            duel=raw.split('[pvp]')[1].split('[/pvp]')[0]
            def numbers(tag,source=raw):
                """只取指定段连续的整数，保留原行列顺序。"""
                return list(map(int,source.split('['+tag+']')[1].split('[')[0].split()))
            cap=max(numbers('growtype maximum level')+(
                numbers('second growtype maximum level') if '[second growtype maximum level]' in raw else []))
            maximum=numbers('maximum level')[0]
            req=numbers('required level')[0]
            step=numbers('required level range')[0]
            width,*data=numbers('level info',duel if '[level info]' in duel else dungeon)
            cool=numbers('start cool time',duel)[0] if '[start cool time]' in duel else 0
            reads=[]
            values=[]
            for level in sorted({req,req+step,60,1,27,59}):
                for rank in (1,2,cap,cap+1):
                    for col in range(width):
                        items=data[col::width]
                        reads.append([level,rank,col])
                        values.append([items[rank-1], *[native(x,rows,rate,items,level,rank,cat,
                            cap,maximum,req,step) for cat in (13,0)],cool])
            cases.append(dict(kind='pvp',job=0,raw=list(p.read(path)),reads=reads))
            expected.append((name,values))
        for actual,(name,values),case in zip(run(cases),expected,cases):
            self.assertEqual(actual['reference'],60)
            self.assertEqual(len(actual['values']),len(values))
            for got,want,read_at in zip(actual['values'],values,case['reads']):
                self.assertEqual(got,want,(name,read_at))


class RoomBalance(unittest.TestCase):
    """实际创建角色、入房、播放及开战。"""
    tearDown = test_pvp.Pvp.tearDown
    peer = test_pvp.Pvp.peer
    start = test_pvp.Pvp.start
    stop = test_pvp.Pvp.stop
    ui = test_pvp.Pvp.ui
    play_clients = test_pvp.Pvp.play_clients
    close_clients = test_pvp.Pvp.close_clients

    def setUp(self):
        """两个独立对局的语音帧名相同，离屏导出时分别存入用例目录。"""
        if root := os.environ.get('DNF_PVP_SCREENSHOTS'):
            folder=Path(root)/self._testMethodName
            folder.mkdir(parents=True,exist_ok=True)
            self.enterContext(patch.dict(os.environ,DNF_PVP_SCREENSHOTS=str(folder)))
        test_pvp.Pvp.setUp(self)

    def test_libra(self):
        """角色动画按入房播放一次，提示音、粒子结束和退房重进走实际场景。"""
        from test_options import ENTER, click
        a=self.peer()
        a.roster()
        a.create('天平甲')
        a.close()
        wait=lambda name:dict(type='wait_status',control=name)
        tick=dict(type='tick',milliseconds=40)
        create=[wait('pvp:create'),click('pvp:create'),click('pvp:confirm'),wait('pvp:map'),tick]
        shot=test_pvp.shot
        result,_=self.ui(ENTER+[
            click('hud:navigation:2'),click('contents:pvp'),wait('game-window:pvp:channel:51'),
            click('game-window:pvp:channel:51'),*create,shot('begin'),
            *([tick]*12),shot('lit'),*([tick]*38),shot('flash'),*([tick]*50),shot('end'),
            click('pvp:close'),*create,shot('again')])
        def state(key):
            """选取唯一席位的实时状态。"""
            return next(iter(result['checkpoints'][key]['town']['waiting'].values()))
        self.assertEqual([state(k)['cues'] for k in ('begin','lit','flash','end','again')],[0,1,2,None,0])
        self.assertGreater(state('lit')['particles'],0)
        self.assertGreater(state('lit')['libra'],state('begin')['libra'])
        self.assertIsNone(state('end')['libra'])
        self.assertEqual(state('end')['particles'],0)
        self.assertEqual(state('begin')['hp'],state('again')['max_hp'])
        self.assertEqual(state('begin')['stats'],state('again')['stats'])

    def test_start_cooldown(self):
        """拔刀斩使用装入角色的 20 秒开场冷却，跨过倒计时末帧才扣时。"""
        def check(tick,first,second):
            """读取冷却终点和实际比赛时钟。"""
            for _ in range(3):
                p=first['pvp']
                self.assertEqual(p['initial_cool_times']['9'],[20000,20000-(p['opening_ms']-4640)])
                first=tick(0)
                tick(1)
        self.play_clients(False,skills=(9,),exercise=check)

    def test_mixed_levels(self):
        """一级角色对六十级角色，使用普通攻击及上挑直至受击端提交同步生命值。"""
        def fight(tick,first,second):
            """读取两端各自创建的角色和对方角色，发送原按键直到命中。"""
            self.assertEqual(first['hp'],second['others'][0]['hp'])
            self.assertEqual(second['hp'],first['others'][0]['hp'])
            self.assertEqual([first['level'],second['level']],[1,60])
            self.assertEqual([first['hp'],second['hp']],[first['max_hp'],second['max_hp']])
            self.assertNotEqual(first['hp'],second['hp'])
            original=second['hp']
            for n in range(600):
                x,y,_=first['position']
                tx,ty,_=second['position']
                keys=dict.fromkeys(['ArrowUp','ArrowDown','ArrowRight','ArrowLeft','KeyX','KeyZ'],False)
                if abs(ty-y)>10:
                    keys['ArrowDown' if ty>y else 'ArrowUp']=True
                if abs(tx-x)>43:
                    keys['ArrowRight' if tx>x else 'ArrowLeft']=True
                elif abs(ty-y)<=10:
                    keys['KeyX']=n%6<3
                    keys['KeyZ']=n%30==0
                first=tick(0,keys=keys)
                second=tick(1)
                if second['hp']<original and first['others'][0]['hp']==second['hp']:
                    return
            self.fail((original,second['hp'],first['others'][0]['hp']))
        self.play_clients(False,levels=(1,60),exercise=fight)


if __name__=='__main__':
    unittest.main()
