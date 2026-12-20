"""隔离测试频道只替换 PARTY_IPINFO 的回环端口，以 UDP 数据报为单位模拟丢失和重复。"""
from contextlib import contextmanager, ExitStack
import select
import socket
import struct
import threading
import time

import test_characters as characters
from test_session_status import frame


def reliable_messages(data):
    """逐块跳过 ACK 与不可靠检查消息，按原聚合长度拆出可靠消息并保留序号。"""
    pos = 0
    while pos < len(data):
        if data[pos] == 0:
            pos += 8 + data[pos + 6] // 8
            continue
        kind, seq, size, sender, _ = struct.unpack_from('<BIHBB', data, pos)
        pos += 9
        end = pos + size
        assert end <= len(data)
        if kind == 1:
            while pos < end:
                length, = struct.unpack_from('<H', data, pos)
                pos += 2
                assert 7 <= length <= end - pos
                yield sender, seq, data[pos:pos + length]
                pos += length
        else:
            pos = end


class PartyLoss:
    """只转发临时测试实例自己分配的两条 UDP 路由，不读取用户会话。"""

    def __init__(self):
        """分开记录首次丢失、在途后续包和同序号重发，便于检查确实触发了故障。"""
        self.routes = {}
        self.dropped = {}
        self.retries = {}
        self.later = set()
        self.transfers = []
        self.confirmed = set()
        self.results_received = threading.Event()
        self.closing_clients = threading.Event()
        self.count = 0

    def addresses(self, data, stack):
        """保留两名玩家的 ActorId、账号、NAT 和 MTU，端口改为测试占有的回环套接字。"""
        body = bytearray((((b << 6) | (b >> 2)) & 255) ^ 0xb5 for b in data[7:-4])
        assert len(body) == 1 + 22 * body[0]
        for start in range(1, len(body), 22):
            actor, = struct.unpack_from('<H', body, start)
            port, = struct.unpack_from('>H', body, start + 10)
            if port not in self.routes:
                sock = stack.enter_context(socket.socket(socket.AF_INET, socket.SOCK_DGRAM))
                sock.bind(('127.0.0.1', 0))
                self.routes[port] = (actor, sock)
            body[start + 2:start + 10] = socket.inet_aton('127.0.0.1') * 2
            struct.pack_into('>H', body, start + 10, self.routes[port][1].getsockname()[1])
        return frame(11, body)

    def forward(self, receiver):
        """丢弃首次换主和首次命中的整份数据报，重复投递重发包，保持消息字节不变。"""
        raw, source = receiver.recvfrom(65535)
        if source[0] != '127.0.0.1' or source[1] not in self.routes:
            return
        actor, sender = self.routes[source[1]]
        dest = next(port for port, (_, sock) in self.routes.items() if sock is receiver)
        self.count += 1
        duplicate = False
        for seat, seq, message in reliable_messages(raw):
            kind, opcode = struct.unpack_from('<BH', message)
            for previous, (slot, index, _, _) in self.dropped.items():
                if slot == seat and seq > index and previous not in self.retries:
                    self.later.add(previous)
            if (kind, opcode) == (2, 6):
                assert message in self.confirmed, "房主在频道确认前广播了换主"
                body = bytes((((b << 3) | (b >> 5)) & 255) ^ 4 for b in message[7:])
                network, uid, master = struct.unpack('<HHH', body)
                if master == actor:
                    continue
                assert network == 0x211 and master == self.routes[dest][0]
                self.transfers.append((actor, master, uid, message))
            elif (kind, opcode) != (2, 0x13):
                continue
            if opcode not in self.dropped:
                self.dropped[opcode] = seat, seq, message, time.monotonic()
                return
            slot, index, original, start = self.dropped[opcode]
            if (slot, index, original) == (seat, seq, message) and opcode not in self.retries:
                self.retries[opcode] = round((time.monotonic() - start) * 1000)
                duplicate = True
        for _ in range(2 if duplicate else 1):
            sender.sendto(raw, ('127.0.0.1', dest))

    @contextmanager
    def connect(self, case):
        """只在两个测试客户端启动期间使用代理，透传原票据和非拓扑消息，退出时恢复端口。"""
        upstream = case.address
        stopped = threading.Event()
        errors = []
        with socket.socket() as listener:
            listener.bind(('127.0.0.1', 0))
            listener.listen()
            listener.settimeout(15)

            def serve():
                """两段 TLS 用测试实例临时证书，按帧转发通知并在同一线程处理 UDP。"""
                try:
                    with ExitStack() as stack:
                        pairs, buffers = {}, {}
                        # 决斗房间的加入者需要等房主建房。接受后一条连接前继续转发前一条。
                        while not stopped.is_set():
                            sockets = [listener, *pairs]
                            # 双端均已收到结算后仍需输送 TLS，先退出的一方会关闭本机 UDP 端口。
                            if not self.results_received.is_set():
                                sockets.extend(s for _, s in self.routes.values())
                            for sock in select.select(sockets, [], [], .03)[0]:
                                if sock is listener:
                                    client, server = characters.tls_proxy(listener, upstream)
                                    stack.enter_context(client)
                                    stack.enter_context(server)
                                    pairs[client], pairs[server] = server, client
                                    buffers[server] = bytearray()
                                    continue
                                if sock not in pairs:
                                    if sock.type == socket.SOCK_DGRAM and not self.results_received.is_set():
                                        self.forward(sock)
                                    continue
                                data = sock.recv(65536)
                                if not data:
                                    # 测试进程依次退出，首个 EOF 不应切断尚在输出结算的另一条连接。
                                    opposite = pairs.pop(sock)
                                    del pairs[opposite]
                                    if not pairs:
                                        return
                                    continue
                                if sock not in buffers:
                                    pairs[sock].sendall(data)
                                    continue
                                buf = buffers[sock]
                                buf.extend(data)
                                while len(buf) >= 7:
                                    kind, op, size = struct.unpack_from('<BHI', buf)
                                    if (kind, op) == (2, 6):
                                        # TLS 回送的原 06 头中是 CRC，并非频道报文长度。
                                        size = 7 + 6
                                    assert size >= 7
                                    if len(buf) < size:
                                        break
                                    packet = bytes(buf[:size])
                                    del buf[:size]
                                    if (kind, op) == (2, 6):
                                        self.confirmed.add(packet)
                                    if (kind, op) == (0, 11):
                                        packet = self.addresses(packet, stack)
                                    pairs[sock].sendall(packet)
                except Exception as exc:
                    # 主动结束离屏进程后，Windows 可能在代理收到 EOF 前报告连接重置。
                    if self.closing_clients.is_set() and isinstance(exc, ConnectionError):
                        return
                    if not stopped.is_set():
                        errors.append(exc)

            worker = threading.Thread(target=serve, daemon=True)
            worker.start()
            case.address = listener.getsockname()
            try:
                yield
            finally:
                case.address = upstream
                stopped.set()
                worker.join(timeout=17)
                assert not worker.is_alive()
                if errors:
                    raise errors[0]
