using System.Net;
using System.Net.Sockets;
using System.Runtime.InteropServices;

namespace Citris60.Server;

/// <summary>
/// Citris 原生 P2P 中继服务（承载 NUDP 块，对应 C++ net/peer_relay.h 与 net/peer_relay.cpp）。
/// 客户端 CB2440 注册帧：{u16 0, u16 12, u32 self, u32 self}；
/// 客户端 CB2830 发送帧：{u16 1, u16 total, u32 self, u32 peer, opaque NUDP blocks}；
/// 服务端改写头部 type 为 u16(3) 后转发给目标对端，CB4210 剥离前 12 字节后消费负载。
/// </summary>
public sealed class PeerRelayServer : IDisposable
{
    /// <summary>
    /// A66 TCPUser 使用 TDoubleCircularQueueBuffer&lt;51200&gt;，可用容量为 51199 字节。
    /// </summary>
    private const int BufferCapacity = 51199;

    /// <summary>
    /// 在线账号中继授权租约句柄（对应 C++ std::shared_ptr&lt;const uint32_t&gt;）。
    /// 支持显式 Dispose 即时吊销，也支持 GC 弱引用自动过期回收。
    /// </summary>
    public sealed class Lease : IDisposable
    {
        private int _disposed;

        public uint Account { get; }
        internal bool IsActive => Volatile.Read(ref _disposed) == 0;

        internal Lease(uint account) => Account = account;

        public void Dispose()
        {
            Interlocked.Exchange(ref _disposed, 1);
            GC.SuppressFinalize(this);
        }

        ~Lease()
        {
            Interlocked.Exchange(ref _disposed, 1);
        }
    }

    private sealed class RelayConnection : IDisposable
    {
        public Socket Socket;
        public uint Account;
        public ulong LastAccess = (ulong)Environment.TickCount64;
        public int Pending;
        public int Sent;
        public ulong ReceivedFrames;
        public ulong QueuedFrames;
        public ulong WrittenFrames;
        public ulong MissingTarget;
        public ulong QueueDrops;
        public ulong WrittenBytes;
        public ulong NextReport;
        public ulong ReportedActivity;
        public int PeakPending;
        public bool Dead;
        public string CloseReason = "socket";
        public readonly List<byte> Input = new(4096);
        public readonly Queue<byte[]> Output = new();
        public readonly HashSet<uint> ReportedPeers = new();

        public RelayConnection(Socket socket) => Socket = socket;

        public void Dispose()
        {
            TcpServer.Close(Socket);
        }
    }

    private readonly object _mutex = new();
    private readonly Dictionary<uint, List<WeakReference<Lease>>> _grants = new();
    private int _maxClients = 100;
    private Socket? _listener;
    private ushort _port;
    private volatile bool _running;
    private Thread? _thread;

    public ushort Port => _port;

    public Lease? Admit(uint account)
    {
        if (account == 0)
            return null;

        var lease = new Lease(account);
        lock (_mutex)
        {
            List<uint>? emptyAccounts = null;
            foreach (var kv in _grants)
            {
                kv.Value.RemoveAll(static weak => !weak.TryGetTarget(out Lease? target) || !target.IsActive);
                if (kv.Value.Count == 0)
                {
                    emptyAccounts ??= [];
                    emptyAccounts.Add(kv.Key);
                }
            }

            if (emptyAccounts is not null)
            {
                foreach (uint key in emptyAccounts)
                    _grants.Remove(key);
            }

            if (!_grants.TryGetValue(account, out var list))
            {
                list = [];
                _grants[account] = list;
            }
            list.Add(new WeakReference<Lease>(lease));
        }

        return lease;
    }

    private bool Authenticated(uint account)
    {
        lock (_mutex)
        {
            if (!_grants.TryGetValue(account, out var leases))
                return false;

            for (int i = 0; i < leases.Count; i++)
            {
                if (leases[i].TryGetTarget(out Lease? lease) && lease.IsActive)
                    return true;
            }

            return false;
        }
    }

    public bool Start(string host, ushort port, uint maxClients) =>
        maxClients <= int.MaxValue && Start(host, port, (int)maxClients);

    public bool Start(string host, ushort port, int maxClients = 100)
    {
        Stop();

        if (maxClients <= 0 || !TcpServer.TryParseIpv4Literal(host, out IPAddress? ip) || ip is null)
            return false;

        try
        {
            var listener = new Socket(AddressFamily.InterNetwork, SocketType.Stream, ProtocolType.Tcp)
            {
                ExclusiveAddressUse = true,
            };
            _listener = listener;

            listener.Bind(new IPEndPoint(ip, port));
            listener.Listen(100);
            listener.Blocking = false;

            if (listener.LocalEndPoint is not IPEndPoint boundEp)
            {
                Stop();
                return false;
            }

            _port = (ushort)boundEp.Port;
            _maxClients = maxClients;
            _running = true;

            _thread = new Thread(() =>
            {
                try
                {
                    Run();
                }
                catch (Exception ex)
                {
                    DnfLog.Err("relay", $"worker failed: {ex.Message}");
                }
                finally
                {
                    _running = false;
                }
            })
            {
                IsBackground = true,
                Name = "PeerRelayWorker",
            };
            _thread.Start();

            DnfLog.Info("relay", $"Citris native TCP relay listening host={host} port={_port} max_client={_maxClients}");
            return true;
        }
        catch
        {
            Stop();
            return false;
        }
    }

    public void Stop()
    {
        _running = false;
        Thread? worker = Interlocked.Exchange(ref _thread, null);
        if (worker is not null && worker.IsAlive && Thread.CurrentThread != worker)
        {
            worker.Join();
        }

        if (_listener is not null)
        {
            TcpServer.Close(_listener);
            _listener = null;
        }

        _port = 0;
        lock (_mutex)
        {
            _grants.Clear();
        }
    }

    private static void ReportTraffic(RelayConnection c, ulong now, bool closing = false)
    {
        ulong activity = c.ReceivedFrames + c.WrittenFrames + c.WrittenBytes;
        if (!closing && (now < c.NextReport || activity == c.ReportedActivity))
            return;

        DnfLog.Info("relay",
            $"traffic account={c.Account} tick={now} closing={(closing ? 1u : 0u)} rx_frames={c.ReceivedFrames} " +
            $"queued_frames={c.QueuedFrames} tx_frames={c.WrittenFrames} tx_bytes={c.WrittenBytes} " +
            $"missing_target={c.MissingTarget} queue_drops={c.QueueDrops} pending={c.Pending} " +
            $"peak_pending={c.PeakPending} input={c.Input.Count} idle_ms={now - c.LastAccess}");

        c.NextReport = now + 5000;
        c.ReportedActivity = activity;
    }

    private void Run()
    {
        var clients = new List<RelayConnection>();
        var registered = new Dictionary<uint, RelayConnection>();
        var readList = new List<Socket>();
        var writeList = new List<Socket>();
        var errorList = new List<Socket>();
        byte[] recvTemp = new byte[16384];

        try
        {
            while (_running)
            {
                Socket? listener = _listener;
                if (listener is null)
                    break;

                ulong now = (ulong)Environment.TickCount64;
                for (int i = 0; i < clients.Count; i++)
                {
                    var c = clients[i];
                    ReportTraffic(c, now);
                    // A66 TCPUser::isIdle: 注册前 5 秒超时，注册后 30 秒超时
                    ulong idleLimit = c.Account != 0 ? 30_000UL : 5_000UL;
                    if (now - c.LastAccess > idleLimit)
                    {
                        c.Dead = true;
                        c.CloseReason = "idle";
                    }
                    if (c.Account != 0 && !Authenticated(c.Account))
                    {
                        c.Dead = true;
                        c.CloseReason = "account_offline";
                    }
                }

                for (int i = clients.Count - 1; i >= 0; i--)
                {
                    var c = clients[i];
                    if (!c.Dead)
                        continue;

                    ReportTraffic(c, now, closing: true);
                    if (registered.TryGetValue(c.Account, out var currentReg) && ReferenceEquals(currentReg, c))
                        registered.Remove(c.Account);

                    DnfLog.Info("relay", $"closed account={c.Account} reason={c.CloseReason}");
                    c.Dispose();
                    clients.RemoveAt(i);
                }

                readList.Clear();
                writeList.Clear();
                errorList.Clear();

                readList.Add(listener);
                for (int i = 0; i < clients.Count; i++)
                {
                    var c = clients[i];
                    readList.Add(c.Socket);
                    errorList.Add(c.Socket);
                    if (c.Pending > 0)
                        writeList.Add(c.Socket);
                }

                try
                {
                    Socket.Select(
                        readList,
                        writeList.Count > 0 ? writeList : null,
                        errorList.Count > 0 ? errorList : null,
                        5_000);
                }
                catch (SocketException ex)
                {
                    if (_running)
                        DnfLog.Err("relay", $"poll failed error={(int)ex.SocketErrorCode}");
                    break;
                }
                catch
                {
                    break;
                }

                if (!_running)
                    break;

                // 先处理当前客户端快照，最后再 Accept，与 C++ WSAPoll 快照索引语义完全一致
                int snapshotCount = clients.Count;
                for (int index = 0; index < snapshotCount; index++)
                {
                    var c = clients[index];
                    if (c.Dead)
                        continue;

                    if (errorList.Contains(c.Socket))
                    {
                        c.Dead = true;
                        continue;
                    }

                    if (readList.Contains(c.Socket))
                    {
                        int available = Math.Min(recvTemp.Length, BufferCapacity - c.Input.Count);
                        if (available <= 0)
                        {
                            c.Dead = true;
                            c.CloseReason = "receive_buffer";
                            continue;
                        }

                        int received = 0;
                        bool wouldBlock = false;
                        try
                        {
                            received = c.Socket.Receive(recvTemp, 0, available, SocketFlags.None);
                        }
                        catch (SocketException ex) when (ex.SocketErrorCode == SocketError.WouldBlock)
                        {
                            wouldBlock = true;
                        }
                        catch
                        {
                            c.Dead = true;
                            continue;
                        }

                        if (!wouldBlock && received == 0)
                        {
                            c.Dead = true;
                            continue;
                        }

                        if (received > 0)
                        {
                            c.Input.EnsureCapacity(c.Input.Count + received);
                            for (int b = 0; b < received; b++)
                                c.Input.Add(recvTemp[b]);

                            int consumed = 0;
                            ReadOnlySpan<byte> inputSpan = CollectionsMarshal.AsSpan(c.Input);
                            while (inputSpan.Length - consumed >= 12)
                            {
                                ReadOnlySpan<byte> frame = inputSpan[consumed..];
                                ushort type = BinaryHelpers.RdU16(frame);
                                ushort length = BinaryHelpers.RdU16(frame.Slice(2, 2));
                                if (length < 12 || length > BufferCapacity || type > 1)
                                {
                                    DnfLog.Warn("relay",
                                        $"invalid frame account={c.Account} type={type} length={length} " +
                                        $"buffered={inputSpan.Length - consumed} source={BinaryHelpers.RdU32(frame.Slice(4, 4))} " +
                                        $"target={BinaryHelpers.RdU32(frame.Slice(8, 4))}");
                                    c.Dead = true;
                                    c.CloseReason = "invalid_frame";
                                    break;
                                }

                                if (inputSpan.Length - consumed < length)
                                    break;

                                uint source = BinaryHelpers.RdU32(frame.Slice(4, 4));
                                uint target = BinaryHelpers.RdU32(frame.Slice(8, 4));
                                if (type == 0)
                                {
                                    // A66 忽略同一已注册连接上的重复注册包
                                    if (c.Account == 0)
                                    {
                                        if (source == 0 || !Authenticated(source))
                                        {
                                            c.Dead = true;
                                            c.CloseReason = "account_offline";
                                            break;
                                        }

                                        if (registered.TryGetValue(source, out var old))
                                        {
                                            old.Dead = true;
                                            old.CloseReason = "replaced";
                                        }

                                        c.Account = source;
                                        registered[source] = c;
                                        DnfLog.Info("relay", $"registered account={source}");
                                    }
                                }
                                else
                                {
                                    if (c.Account == 0)
                                    {
                                        c.Dead = true;
                                        c.CloseReason = "not_registered";
                                        break;
                                    }

                                    c.ReceivedFrames++;
                                    c.LastAccess = now;

                                    if (registered.TryGetValue(target, out var destination) && !destination.Dead)
                                    {
                                        // A66 send 在队列溢出时返回 -4 丢包，不断开连接
                                        if (length <= BufferCapacity - destination.Pending)
                                        {
                                            byte[] forwarded = frame[..length].ToArray();
                                            forwarded[0] = 3;
                                            forwarded[1] = 0;
                                            destination.Output.Enqueue(forwarded);
                                            destination.Pending += length;
                                            c.QueuedFrames++;
                                            if (destination.Pending > destination.PeakPending)
                                                destination.PeakPending = destination.Pending;

                                            if (c.ReportedPeers.Count < 64 && c.ReportedPeers.Add(target))
                                                DnfLog.Info("relay", $"forwarding source={source} target={target} bytes={length}");
                                        }
                                        else
                                        {
                                            if (++c.QueueDrops == 1)
                                            {
                                                DnfLog.Warn("relay",
                                                    $"drop reason=queue_full account={c.Account} source={source} target={target} " +
                                                    $"bytes={length} pending={destination.Pending} tick={now}");
                                            }
                                        }
                                    }
                                    else
                                    {
                                        if (++c.MissingTarget == 1)
                                        {
                                            DnfLog.Warn("relay",
                                                $"drop reason=target_unavailable account={c.Account} source={source} target={target} " +
                                                $"bytes={length} tick={now}");
                                        }
                                    }
                                }

                                consumed += length;
                            }

                            if (consumed > 0)
                                c.Input.RemoveRange(0, consumed);
                        }
                    }

                    if (!c.Dead && writeList.Contains(c.Socket))
                    {
                        int budget = BufferCapacity;
                        while (c.Pending > 0 && budget > 0 && c.Output.Count > 0)
                        {
                            byte[] outFrame = c.Output.Peek();
                            int count = Math.Min(budget, outFrame.Length - c.Sent);
                            int sent;
                            try
                            {
                                sent = c.Socket.Send(outFrame, c.Sent, count, SocketFlags.None);
                            }
                            catch (SocketException ex) when (ex.SocketErrorCode == SocketError.WouldBlock)
                            {
                                break;
                            }
                            catch
                            {
                                c.Dead = true;
                                break;
                            }

                            if (sent <= 0)
                            {
                                c.Dead = true;
                                break;
                            }

                            c.Sent += sent;
                            c.Pending -= sent;
                            budget -= sent;
                            c.WrittenBytes += (ulong)sent;
                            if (c.Sent == outFrame.Length)
                            {
                                c.WrittenFrames++;
                                c.Output.Dequeue();
                                c.Sent = 0;
                            }
                        }
                    }
                }

                if (readList.Contains(listener))
                {
                    Socket? clientSock = null;
                    try
                    {
                        clientSock = listener.Accept();
                    }
                    catch
                    {
                        clientSock = null;
                    }

                    if (clientSock is not null)
                    {
                        if (clients.Count >= _maxClients)
                        {
                            TcpServer.Close(clientSock);
                            continue;
                        }

                        try
                        {
                            clientSock.Blocking = false;
                            clientSock.NoDelay = true;
                            clients.Add(new RelayConnection(clientSock));
                        }
                        catch
                        {
                            TcpServer.Close(clientSock);
                        }
                    }
                }
            }
        }
        finally
        {
            for (int i = 0; i < clients.Count; i++)
                clients[i].Dispose();
        }
    }

    public void Dispose() => Stop();
}
