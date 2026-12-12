"""完整执行原命中历史/重复时钟消费者及原哈希容器，不替换查找、插入或重置。"""
from __future__ import annotations
import struct
from reference_attack_info_exe import OriginalAttackInfo


class OriginalHitHistory(OriginalAttackInfo):
    """只提供对象归属 getter、全局时钟与无系统堆分配；原容器与算法仍执行。"""
    def __init__(self):
        """创建原递归虚接口，目标身份用私有映像地址表示，不读取用户运行中的客户端。"""
        super().__init__()
        self.cpu.mem_write(self.code+0x4000,bytes.fromhex('8b8180040000 c3'))
        for slot,address in [(0x1d4,self.code+0x4000),(0x1b0,0x4fec00),(0x1b4,0x4fc030)]:self.write_i(self.actor_table+slot,address)
        self.flag=0x20b1000

    def initialize_map(self,address):
        """建立原空哈希表的循环链表与九个桶，增长、分裂和链表操作由原库函数执行。"""
        head=self.allocate(16);buckets=self.allocate(36)
        self.cpu.mem_write(head,struct.pack('<4I',head,head,0,0))
        self.cpu.mem_write(buckets,struct.pack('<9I',*([head]*9)))
        self.cpu.mem_write(address,struct.pack('<10I',0,0,head,0,0,buckets,buckets+36,buckets+36,1,1))

    def snapshot(self):
        """读取原容器实际存储，地址转换为用例身份只用于跨语言比较。"""
        output={}
        for identity,address in self.addresses.items():
            record=dict(owner=self.owners[identity],history=dict(objects=[],repeat_times={}))
            for field,key in [(0x3fc,'objects'),(0x454,'repeat_times')]:
                head=self.read_i(address+field+8);node=self.read_i(head)
                while node!=head:
                    target=self.identities[self.read_i(node+8)]
                    if key=='objects':record['history'][key].append(target)
                    else:record['history'][key][str(target)]=self.read_i(node+12)
                    node=self.read_i(node)
                if key=='objects':record['history'][key].sort()
            output[str(identity)]=record
        return output

    def initialize(self,case):
        """为一个有效归属图建立独立对象和原空容器，不调用任何用例操作。"""
        self.reset();self.owners={int(key):value for key,value in case['owners'].items()}
        if len(self.owners)>12:raise ValueError('native fixture object capacity exceeded')
        self.addresses={identity:0x20f0000+index*0x800 for index,identity in enumerate(self.owners)}
        self.identities={address:identity for identity,address in self.addresses.items()}
        for identity,address in self.addresses.items():
            self.cpu.mem_write(address,bytes(0x500));self.write_i(address,self.actor_table)
            self.write_i(address+0x480,self.addresses[self.owners[identity]])
            for field in (0x3fc,0x454):self.initialize_map(address+field)

    def run(self,case):
        """按序运行原四个入口，保留同一对象和哈希表，覆盖真实清空与重新插入。"""
        self.initialize(case)
        trace=[]
        for operation in case['operations']:
            kind=operation['kind'];receiver=self.addresses[operation.get('attacker',operation.get('object'))];result=None
            if kind in ('contains','record'):
                target=operation['target'];target=0 if target is None else self.addresses[target]
                value=self.call(0x4fc030 if kind=='contains' else 0x4fec00,[target],receiver=receiver)
                if kind=='contains':result=bool(value&255)
            elif kind=='repeat':
                self.write_i(0x20c7020,operation['now_ms']);self.cpu.mem_write(self.flag,bytes([operation['already_hit']]))
                self.call(0x4fec90,[self.flag,self.addresses[operation['target']]],receiver=receiver)
                result=bool(self.cpu.mem_read(self.flag,1)[0])
            elif kind=='reset':self.call(0x43e6f0,[],receiver=receiver)
            else:raise ValueError('unknown native history operation')
            trace.append(dict(result=result,objects=self.snapshot()))
        return trace
