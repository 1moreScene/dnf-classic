"""直接执行固定版本的正文校验、变换、数据块及 ACK 机器码，套接字边界只捕获字节。"""
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_ESP
from reference_skill_exe import OriginalSkills


class OriginalNudp(OriginalSkills):
    """保护值、CRC 初始化器及 NUDP 字段布局均使用原实现。"""
    def __init__(self):
        """建立私有 NUDPCore/连接内存，替换系统发送和已另测的容器交付边界。"""
        super().__init__();self.cpu.mem_map(0x3000000,0x20000)
        self.core=0x3000000;self.peer=0x3010000;self.buffer=0x2090000;self.seed=0x20c7f00
        self.cpu.mem_write(0x116430d,b'\1');self.write_i(0x1164310,0x10203040)
        for function in [0xcfd550,0xcfd570,0xcfd5f0]:self.call(function,[])
        self.protect(self.seed,0)
        # Windows 字节序与 sendto 外部接口；原组包循环和原字段写入不替换。
        for pointer,code in [(0xd0163c,bytes.fromhex('8b442404 0fc8 c20400')),(0xd01638,bytes.fromhex('8b442404 66c1c808 c20400'))]:
            address=self.allocate(32);self.cpu.mem_write(address,code);self.write_i(pointer,address)
        self.send=self.allocate(32);self.cpu.mem_write(self.send,bytes.fromhex('c21800'));self.write_i(0xd01650,self.send)
        self.cpu.hook_add(UC_HOOK_CODE,self.capture,begin=self.send,end=self.send)
        for address,pop in [(0x947550,0),(0xbe5d70,16),(0xbe5eb0,16),(0xbe4c10,24)]:self.cpu.mem_write(address,b'\xc2'+struct.pack('<H',pop) if pop else b'\xc3')
        self.cpu.mem_write(0xbe5ba0,bytes.fromhex('31c0 c3'))
        # ACK 的可靠队列查询边界由夹具提供，位图构造和消费指令保持原文。
        self.cpu.mem_write(0xbe49b0,b'\xc3');self.cpu.mem_write(0xbe4950,bytes.fromhex('c20400'))
        self.cpu.mem_write(0xbe5950,b'\xc3');self.cpu.mem_write(0xbe54b0,bytes.fromhex('c20c00'))
        for address in [0xbe49b0,0xbe4950,0xbe5950,0xbe54b0]:self.cpu.hook_add(UC_HOOK_CODE,self.query,begin=address,end=address)
        self.clock=self.allocate(32);self.cpu.mem_write(self.clock,b'\xc3');self.write_i(0xd0128c,self.clock)
        self.cpu.hook_add(UC_HOOK_CODE,self.query,begin=self.clock,end=self.clock)
        self.cpu.mem_write(0xbe6090,bytes.fromhex('c20400'));self.cpu.mem_write(0xbe60b0,b'\xc3');self.cpu.mem_write(0xbe3b70,bytes.fromhex('c20400'))

    def capture(self,cpu,address,size,data):
        """系统边界只记录原发送指针和长度，并回报发送完成。"""
        stack=cpu.reg_read(UC_X86_REG_ESP);length=self.read_i(stack+12);pointer=self.read_i(stack+8)
        self.sent=bytes(cpu.mem_read(pointer,length));cpu.reg_write(UC_X86_REG_EAX,length)

    def query(self,cpu,address,size,data):
        """提供队列既有序号集合，原 ACK 代码负责最大跨度、位顺序和累计确认。"""
        stack=cpu.reg_read(UC_X86_REG_ESP)
        if address==self.clock:cpu.reg_write(UC_X86_REG_EAX,self.now)
        elif address==0xbe49b0:cpu.reg_write(UC_X86_REG_EAX,self.end)
        elif address==0xbe4950:cpu.reg_write(UC_X86_REG_EAX,int(self.read_i(stack+4) in self.received))
        elif address==0xbe5950:cpu.reg_write(UC_X86_REG_EAX,self.oldest)
        else:self.acknowledged.append([self.read_i(stack+4),self.read_i(stack+12)])

    def message(self,kind,opcode,body):
        """执行原 B3C7F0 和有零保护种子参数的 92B770；不是频道的缺省密钥分支。"""
        self.cpu.mem_write(self.buffer,body or b'\0');crc=self.call(0xb3c7f0,[self.buffer,len(body)])&0xffffffff
        self.protect(self.seed,0);self.call(0x92b770,[self.buffer,len(body),self.seed])
        return struct.pack('<BHI',kind,opcode,crc)+bytes(self.cpu.mem_read(self.buffer,len(body)))

    def block(self,reliable,sequence,sender,tag,payload):
        """执行 BE1E70 或 BE2280 到真实 sendto 边界，不连接原客户端或真实服务器。"""
        self.cpu.mem_write(self.core,bytes(0x1000));self.cpu.mem_write(self.peer,bytes(0x500))
        self.write_i(self.core+0x7fc+4,self.peer);self.cpu.mem_write(self.core+0x81d,b'\1')
        self.write_i(self.peer+0x418,0);self.write_i(self.peer+0xa4,sequence);self.write_i(self.peer+0x100,sequence)
        self.write_i(self.peer+0x1c,0x7f000001);self.cpu.mem_write(self.peer+0x20,struct.pack('<H',19000))
        self.cpu.mem_write(self.buffer,payload or b'\0');self.sent=None
        self.call(0xbe1e70 if reliable else 0xbe2280,[self.buffer,len(payload),1,sender,tag,0],self.core)
        assert self.sent is not None
        return self.sent

    def ack(self,sender,next_sequence,received):
        """原 BE55D0 从已交付序号与乱序集合生成 ACK，包括整八位时额外尾字节。"""
        self.cpu.mem_write(self.peer,bytes(0x500));self.write_i(self.peer+0x70,next_sequence);self.write_i(self.peer+0x74,1)
        self.received=set(received);self.end=max([next_sequence]+[value+1 for value in received])
        # 被隔离的可靠队列已经处理当前数据；其后 ACK 生成指令完整执行。
        self.cpu.mem_write(self.buffer,bytes(8));self.call(0xbe55d0,[self.buffer,8,1000,0,0,sender],self.peer)
        size=struct.unpack('<H',self.cpu.mem_read(self.peer+0x416,2))[0]
        return b'\0'+bytes(self.cpu.mem_read(self.peer+0x315,size))

    def receive_ack(self,raw,oldest):
        """原 BE5530 消费累计确认和逐位确认，记录公共出队消费者的序号与分类。"""
        self.cpu.mem_write(self.buffer,raw[1:]);self.oldest=oldest;self.acknowledged=[]
        consumed=self.call(0xbe5530,[self.buffer,len(raw)-1,1000],self.peer)
        return consumed+1,self.acknowledged

    def resend_due(self,sent,now):
        """原 BE59A0 的无符号加法与严格比较，包括 GetTickCount 回绕前后。"""
        head=self.peer+0x500;node=self.peer+0x520;packet=self.peer+0x1000
        self.write_i(self.peer+0x20,head);self.write_i(self.peer+0x24,1);self.write_i(head,node);self.write_i(node+8,packet)
        self.write_i(packet+0x810,sent);self.now=now
        return bool(self.call(0xbe59a0,[600,self.buffer],self.peer)&255)

    def aggregate(self,mtu,payloads):
        """执行原 BDF510 的 MTU 封顶和二字节长度计数，不替换聚合指令。"""
        aggregate=self.peer+0x2000
        self.cpu.mem_write(aggregate,bytes(0x810));self.write_i(aggregate+0x80c,mtu)
        result=[]
        for payload in payloads:
            self.cpu.mem_write(self.buffer,payload or b'\0')
            accepted=bool(self.call(0xbdf510,[self.buffer,len(payload)],aggregate)&255)
            size=self.read_i(aggregate+0x800)
            result.append((accepted,bytes(self.cpu.mem_read(aggregate,size))))
        return result
