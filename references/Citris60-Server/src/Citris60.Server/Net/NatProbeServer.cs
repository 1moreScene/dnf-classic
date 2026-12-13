using System.Buffers.Binary;
using System.Diagnostics;
using System.Net;
using System.Net.Sockets;

namespace Citris60.Server;

/// <summary>
/// 双 UDP 端口 NAT 类型探测服务器（对应 C++ net/nat_probe.h 与 net/nat_probe.cpp）。
/// 请求字节 1 在原接收端口回复，请求字节 5 在交叉副端口回复；响应固定 7 字节：{2, ip_be_as_le32, port_le16}。
/// </summary>
public sealed class NatProbeServer : IDisposable
{
    private const int SioUdpConnReset = unchecked((int)0x9800000C);

    private readonly Socket?[] _sockets = new Socket?[2];
    private readonly ushort[] _ports = new ushort[2];
    private volatile bool _running;
    private Thread? _thread;

    public IReadOnlyList<ushort> Ports => _ports;
    public ushort PrimaryPort => _ports[0];
    public ushort SecondaryPort => _ports[1];

    public bool Start(string host, ushort primary, ushort secondary)
    {
        Stop();

        if (!TcpServer.TryParseIpv4Literal(host, out IPAddress? address) ||
            address is null ||
            (primary != 0 && primary == secondary))
        {
            return false;
        }

        _ports[0] = primary;
        _ports[1] = secondary;

        for (int i = 0; i < _sockets.Length; i++)
        {
            try
            {
                var sock = new Socket(AddressFamily.InterNetwork, SocketType.Dgram, ProtocolType.Udp)
                {
                    ExclusiveAddressUse = true,
                };
                _sockets[i] = sock;

                DisableUdpConnReset(sock);
                sock.Bind(new IPEndPoint(address, _ports[i]));
                sock.Blocking = false;

                if (sock.LocalEndPoint is not IPEndPoint localEp)
                {
                    Stop();
                    return false;
                }

                _ports[i] = (ushort)localEp.Port;
            }
            catch (SocketException ex)
            {
                DnfLog.Err("nat", $"UDP bind failed host={host} port={_ports[i]} error={(int)ex.SocketErrorCode}");
                Stop();
                return false;
            }
            catch
            {
                DnfLog.Err("nat", $"UDP bind failed host={host} port={_ports[i]} error=-1");
                Stop();
                return false;
            }
        }

        _running = true;
        try
        {
            _thread = new Thread(() =>
            {
                try
                {
                    Run();
                }
                catch (Exception ex)
                {
                    DnfLog.Err("nat", $"UDP worker failed: {ex.Message}");
                }
                finally
                {
                    _running = false;
                }
            })
            {
                IsBackground = true,
                Name = "NatProbeWorker",
            };
            _thread.Start();
        }
        catch
        {
            Stop();
            throw;
        }

        DnfLog.Info("nat", $"UDP probe listening host={host} ports={_ports[0]},{_ports[1]}");
        return true;
    }

    public void Stop()
    {
        _running = false;
        Thread? worker = Interlocked.Exchange(ref _thread, null);
        if (worker is not null && worker.IsAlive && Thread.CurrentThread != worker)
        {
            worker.Join();
        }

        for (int i = 0; i < _sockets.Length; i++)
        {
            if (_sockets[i] is not null)
            {
                TcpServer.Close(_sockets[i]);
                _sockets[i] = null;
            }
        }

        _ports[0] = 0;
        _ports[1] = 0;
    }

    private void Run()
    {
        long windowStart = Stopwatch.GetTimestamp();
        var requests = new Dictionary<uint, uint>();
        uint total = 0;
        var readList = new List<Socket>(2);
        byte[] recvBuf = new byte[64];
        byte[] response = new byte[7];
        Span<byte> ipBytes = stackalloc byte[4];

        while (_running)
        {
            Socket? s0 = _sockets[0];
            Socket? s1 = _sockets[1];
            if (s0 is null || s1 is null)
                break;

            readList.Clear();
            readList.Add(s0);
            readList.Add(s1);

            try
            {
                Socket.Select(readList, null, null, 100_000);
            }
            catch (SocketException ex)
            {
                if (_running)
                    DnfLog.Err("nat", $"UDP select failed error={(int)ex.SocketErrorCode}");
                break;
            }
            catch
            {
                break;
            }

            if (!_running)
                break;
            if (readList.Count == 0)
                continue;

            long now = Stopwatch.GetTimestamp();
            if (Stopwatch.GetElapsedTime(windowStart, now) >= TimeSpan.FromSeconds(1))
            {
                windowStart = now;
                requests.Clear();
                total = 0;
            }

            for (int i = 0; i < 2; i++)
            {
                Socket? sock = _sockets[i];
                if (sock is null || !readList.Contains(sock))
                    continue;

                EndPoint remoteAny = new IPEndPoint(IPAddress.Any, 0);
                int length;
                try
                {
                    length = sock.ReceiveFrom(recvBuf, 0, recvBuf.Length, SocketFlags.None, ref remoteAny);
                }
                catch
                {
                    continue;
                }

                byte reqCode = length == 1 ? recvBuf[0] : (byte)0;
                if (length != 1 || (reqCode != 1 && reqCode != 5) ||
                    remoteAny is not IPEndPoint peer ||
                    peer.AddressFamily != AddressFamily.InterNetwork ||
                    peer.Port == 0 ||
                    total >= 256)
                {
                    continue;
                }

                if (!peer.Address.TryWriteBytes(ipBytes, out int ipWritten) || ipWritten != 4)
                    continue;

                // 对应 Winsock peer.sin_addr.s_addr
                uint sAddr = BinaryHelpers.RdU32(ipBytes);
                if (sAddr == 0)
                    continue;

                requests.TryGetValue(sAddr, out uint count);
                if (count >= 32)
                    continue;

                requests[sAddr] = count + 1;
                total++;

                // 对应 C++: address = ntohl(peer.sin_addr.s_addr), port = ntohs(peer.sin_port)
                // response = {2, (u8)address, (u8)(address>>8), (u8)(address>>16), (u8)(address>>24), (u8)port, (u8)(port>>8)}
                uint hostOrderAddress = BinaryPrimitives.ReadUInt32BigEndian(ipBytes);
                ushort port = (ushort)peer.Port;

                response[0] = 2;
                response[1] = (byte)hostOrderAddress;
                response[2] = (byte)(hostOrderAddress >> 8);
                response[3] = (byte)(hostOrderAddress >> 16);
                response[4] = (byte)(hostOrderAddress >> 24);
                response[5] = (byte)port;
                response[6] = (byte)(port >> 8);

                int senderIdx = reqCode == 5 ? 1 - i : i;
                Socket? senderSock = _sockets[senderIdx];
                if (senderSock is null)
                    continue;

                try
                {
                    int sent = senderSock.SendTo(response, 0, response.Length, SocketFlags.None, peer);
                    if (sent != response.Length)
                        DnfLog.Warn("nat", "UDP response failed error=0");
                }
                catch (SocketException ex)
                {
                    DnfLog.Warn("nat", $"UDP response failed error={(int)ex.SocketErrorCode}");
                }
                catch
                {
                    DnfLog.Warn("nat", "UDP response failed error=-1");
                }
            }
        }
    }

    private static void DisableUdpConnReset(Socket socket)
    {
        try
        {
            socket.IOControl(SioUdpConnReset, [0, 0, 0, 0], null);
        }
        catch
        {
            // 非 Windows 环境或不支持该控制码时忽略
        }
    }

    public void Dispose() => Stop();
}
