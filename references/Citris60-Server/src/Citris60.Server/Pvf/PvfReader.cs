using System.Text;

namespace Citris60.Server;

/// <summary>
/// Script.pvf 容器直读器（原生兼容标准 GUID 头与 Citris 客户端 AES-128-CBC 加密头，同时支持经典与 0x81A79011 变体目录树/条目解密及 CRC32 校验）。
/// </summary>
public sealed class PvfReader
{
    public sealed class Entry
    {
        public uint Number { get; init; }
        public string Path { get; init; } = string.Empty;
        public uint Tail0 { get; init; }
        public uint Tail1 { get; init; }
        public uint Tail2 { get; init; }
    }

    private static readonly uint[] CrcTable = BuildCrcTable();
    private static readonly Lazy<Encoding> Cp949 = new(() => Encoding.GetEncoding(949));

    private readonly byte[] _archive = [];
    private readonly int _bodyBase;
    private readonly bool _classic;
    private readonly List<Entry> _entries = [];
    private readonly Dictionary<string, int> _byPath = new(StringComparer.Ordinal);

    public bool Ok { get; }
    public string Error { get; } = string.Empty;
    public string Guid { get; } = string.Empty;
    public uint D4 { get; }
    public bool IsCitrisEncrypted { get; }
    public bool IsClassic => _classic;
    public IReadOnlyList<Entry> Entries => _entries;
    public int Count => _entries.Count;
    public ClientStringPack? StringPack { get; set; }

    static PvfReader()
    {
        Encoding.RegisterProvider(CodePagesEncodingProvider.Instance);
    }

    public PvfReader(string path, PvfKeyMaterial? keyMaterial = null)
    {
        if (string.IsNullOrWhiteSpace(path) || !File.Exists(path))
        {
            Error = "open failed";
            return;
        }

        try
        {
            using var fs = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            long len = fs.Length;
            if (len <= 0 || len > int.MaxValue)
            {
                Error = "size invalid";
                return;
            }
            var buffer = new byte[len];
            fs.ReadExactly(buffer);
            _archive = buffer;
        }
        catch (IOException)
        {
            Error = "read failed (file locked by another process)";
            return;
        }
        catch
        {
            Error = "read failed";
            return;
        }

        if (TryInitializeFromArchive(keyMaterial, out string guid, out uint d4, out int bodyBase, out bool classic, out bool isCitris, out string err))
        {
            Guid = guid;
            D4 = d4;
            _bodyBase = bodyBase;
            _classic = classic;
            IsCitrisEncrypted = isCitris;
            Ok = true;
        }
        else
        {
            Error = err;
        }
    }

    public PvfReader(byte[] archive, PvfKeyMaterial? keyMaterial = null)
    {
        if (archive is null)
        {
            Error = "open failed";
            return;
        }

        _archive = archive;
        if (TryInitializeFromArchive(keyMaterial, out string guid, out uint d4, out int bodyBase, out bool classic, out bool isCitris, out string err))
        {
            Guid = guid;
            D4 = d4;
            _bodyBase = bodyBase;
            _classic = classic;
            IsCitrisEncrypted = isCitris;
            Ok = true;
        }
        else
        {
            Error = err;
        }
    }

    private bool TryInitializeFromArchive(
        PvfKeyMaterial? keyMaterial,
        out string guid,
        out uint d4,
        out int bodyBase,
        out bool classic,
        out bool isCitrisEncrypted,
        out string error)
    {
        guid = string.Empty;
        d4 = 0;
        bodyBase = 0;
        classic = false;
        isCitrisEncrypted = false;
        error = string.Empty;

        if (_archive.Length < 20)
        {
            error = "size invalid";
            return false;
        }

        uint treeLen;
        uint treeKey;
        uint fileCount;
        byte[] encryptedTree;

        uint candidateGuidLen = BinaryHelpers.RdU32(_archive, 0);
        if (candidateGuidLen is > 0 and <= 256 && 4 + (int)candidateGuidLen + 16 <= _archive.Length)
        {
            int cursor = 4;
            guid = Encoding.ASCII.GetString(_archive, cursor, (int)candidateGuidLen);
            cursor += (int)candidateGuidLen;

            d4 = BinaryHelpers.RdU32(_archive, cursor);
            treeLen = BinaryHelpers.RdU32(_archive, cursor + 4);
            treeKey = BinaryHelpers.RdU32(_archive, cursor + 8);
            fileCount = BinaryHelpers.RdU32(_archive, cursor + 12);
            cursor += 16;

            if (treeLen == 0 || (treeLen % 4) != 0 || fileCount == 0 ||
                (long)cursor + treeLen > _archive.Length)
            {
                error = "tree header invalid";
                return false;
            }

            encryptedTree = new byte[treeLen];
            Buffer.BlockCopy(_archive, cursor, encryptedTree, 0, (int)treeLen);
            bodyBase = cursor + (int)treeLen;
            isCitrisEncrypted = false;
        }
        else if (_archive.Length >= 80 && PvfConverter.TryDecryptCitrisHeaderAndTree(
                     _archive,
                     out guid,
                     out d4,
                     out treeKey,
                     out fileCount,
                     out encryptedTree,
                     out bodyBase,
                     out string citrisErr,
                     keyMaterial))
        {
            treeLen = (uint)encryptedTree.Length;
            isCitrisEncrypted = true;
        }
        else
        {
            error = "guid header invalid";
            return false;
        }

        byte[] classicTree = (byte[])encryptedTree.Clone();
        for (int off = 0; off + 4 <= classicTree.Length; off += 4)
            BinaryHelpers.WrU32(classicTree, off, Ror6(BinaryHelpers.RdU32(classicTree, off) ^ treeKey));

        if (Crc32(classicTree, fileCount) == treeKey)
        {
            classic = true;
            int tc = 0;
            for (uint idx = 0; idx < fileCount; idx++)
            {
                if (tc + 8 > classicTree.Length) { error = "classic tree truncated"; return false; }
                uint number = BinaryHelpers.RdU32(classicTree, tc);
                uint pathLen = BinaryHelpers.RdU32(classicTree, tc + 4);
                tc += 8;
                if (pathLen == 0 || pathLen > 8192 || tc + (int)pathLen + 12 > classicTree.Length)
                {
                    error = "classic entry path invalid";
                    return false;
                }
                int actualPathLen = (int)pathLen;
                while (actualPathLen > 0 && classicTree[tc + actualPathLen - 1] == 0)
                    actualPathLen--;
                string entryPath = Encoding.ASCII.GetString(classicTree, tc, actualPathLen);
                tc += (int)pathLen;

                uint tail0 = BinaryHelpers.RdU32(classicTree, tc);
                uint tail1 = BinaryHelpers.RdU32(classicTree, tc + 4);
                uint tail2 = BinaryHelpers.RdU32(classicTree, tc + 8);
                tc += 12;

                long padded = ((long)tail0 + 3) & ~3L;
                if (tail2 > (ulong)(_archive.Length - bodyBase) ||
                    padded > (_archive.Length - bodyBase - (long)tail2))
                {
                    error = "classic entry body invalid";
                    return false;
                }

                _entries.Add(new Entry
                {
                    Number = number,
                    Path = entryPath,
                    Tail0 = tail0,
                    Tail1 = tail1,
                    Tail2 = tail2,
                });
            }

            if (classicTree.Length - tc > 3)
            {
                error = "classic index padding invalid";
                return false;
            }
            for (int pad = tc; pad < classicTree.Length; pad++)
            {
                if (classicTree[pad] != 0)
                {
                    error = "classic index padding invalid";
                    return false;
                }
            }
        }
        else
        {
            byte[] tree = encryptedTree;
            for (int off = 0; off + 4 <= tree.Length; off += 4)
                BinaryHelpers.WrU32(tree, off, Ror6(BinaryHelpers.RdU32(tree, off) ^ 0x81A79011u ^ treeKey));

            int tc = 0;
            for (uint idx = 0; idx < fileCount; idx++)
            {
                if (tc + 8 > tree.Length) { error = "tree truncated"; return false; }
                uint number = BinaryHelpers.RdU32(tree, tc);
                uint pathLen = BinaryHelpers.RdU32(tree, tc + 4);
                tc += 8;
                if (pathLen == 0 || pathLen > 4096 || tc + (int)pathLen + 12 > tree.Length)
                {
                    error = "entry path invalid";
                    return false;
                }
                int actualPathLen = (int)pathLen;
                while (actualPathLen > 0 && tree[tc + actualPathLen - 1] == 0)
                    actualPathLen--;
                string entryPath = Encoding.ASCII.GetString(tree, tc, actualPathLen);
                tc += (int)pathLen;

                uint tail0 = BinaryHelpers.RdU32(tree, tc);
                uint tail1 = BinaryHelpers.RdU32(tree, tc + 4);
                uint tail2 = BinaryHelpers.RdU32(tree, tc + 8);
                tc += 12;

                _entries.Add(new Entry
                {
                    Number = number,
                    Path = entryPath,
                    Tail0 = tail0,
                    Tail1 = tail1,
                    Tail2 = tail2,
                });
            }
        }

        for (int i = 0; i < _entries.Count; i++)
            _byPath[Normalize(_entries[i].Path)] = i;

        return true;
    }

    public static string Normalize(string path)
    {
        if (string.IsNullOrEmpty(path)) return string.Empty;
        var sb = new StringBuilder(path.Length);
        foreach (char raw in path)
        {
            char c = raw == '\\' ? '/' : raw;
            if (c is >= 'A' and <= 'Z')
                c = (char)(c - 'A' + 'a');
            sb.Append(c);
        }
        int start = 0;
        while (start < sb.Length && sb[start] == '/')
            start++;
        return start == 0 ? sb.ToString() : sb.ToString(start, sb.Length - start);
    }

    public Entry? Find(string virtualPath)
    {
        return _byPath.TryGetValue(Normalize(virtualPath), out int index) ? _entries[index] : null;
    }

    public byte[] Read(string virtualPath)
    {
        Entry? entry = Find(virtualPath);
        if (entry is null || entry.Tail0 == 0)
            return [];

        int length = (int)entry.Tail0;
        int padded = (length + 3) & ~3;
        long offset = (long)_bodyBase + entry.Tail2;
        if (offset < _bodyBase || offset > _archive.Length || padded > _archive.Length - offset)
            return [];

        byte[] buf = new byte[padded];
        Buffer.BlockCopy(_archive, (int)offset, buf, 0, padded);
        for (int off = 0; off < padded; off += 4)
        {
            uint v = BinaryHelpers.RdU32(buf, off) ^ entry.Tail1;
            if (!_classic) v ^= 0x81A79011u;
            BinaryHelpers.WrU32(buf, off, Ror6(v));
        }

        if (_classic && Crc32(buf, entry.Number) != entry.Tail1)
            return [];

        if (padded == length)
            return buf;

        byte[] trimmed = new byte[length];
        Buffer.BlockCopy(buf, 0, trimmed, 0, length);
        return trimmed;
    }

    public string ReadText(string virtualPath)
    {
        byte[] raw = Read(virtualPath);
        return raw.Length == 0 ? string.Empty : Cp949.Value.GetString(raw);
    }

    public static uint Crc32(ReadOnlySpan<byte> data, uint seed = 0)
    {
        uint crc = ~seed;
        for (int i = 0; i < data.Length; i++)
            crc = CrcTable[(crc ^ data[i]) & 0xFF] ^ (crc >> 8);
        return ~crc;
    }

    private static uint Ror6(uint v) => (v >> 6) | (v << 26);

    private static uint[] BuildCrcTable()
    {
        var values = new uint[256];
        for (uint i = 0; i < 256; i++)
        {
            uint v = i;
            for (int bit = 0; bit < 8; bit++)
                v = (v & 1) != 0 ? (0xEDB88320u ^ (v >> 1)) : (v >> 1);
            values[i] = v;
        }
        return values;
    }
}
