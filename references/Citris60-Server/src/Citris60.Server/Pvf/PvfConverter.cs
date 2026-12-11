using System.Security.Cryptography;
using System.Text;

namespace Citris60.Server;

/// <summary>
/// PVF 容器外层封装格式。
/// </summary>
public enum PvfContainerFormat : byte
{
    Unknown = 0,
    StandardGuid = 1,
    CitrisEncrypted = 2,
}

/// <summary>
/// PVF 双向转换目标格式。
/// </summary>
public enum PvfConvertTarget : byte
{
    Auto = 0,
    StandardGuid = 1,
    CitrisEncrypted = 2,
}

/// <summary>
/// Citris 客户端运行时 PVF 头部密钥派生参数（对应 DNF.exe 0x00BF3670 与 Citris.dll 0xE4B0 钩子）。
/// 默认固定输入密钥串为 32 个 '0'（KEY = 16 字节 0x00，IV = MD5(KEY_HEX) = CD9E459EA708A948D5C2F5A6CA8838CF，分块参数 17 / 11）。
/// </summary>
public sealed class PvfKeyMaterial
{
    public const string DefaultCitrisKeyHex = "00000000000000000000000000000000";

    public static PvfKeyMaterial CitrisDefault { get; } = FromKeyHex(DefaultCitrisKeyHex);

    public byte[] Key { get; }
    public byte[] Iv { get; }
    public string IvHexUpper { get; }
    public int ChunkDiv { get; }
    public int ModSkip { get; }

    private PvfKeyMaterial(byte[] key, byte[] iv, string ivHexUpper, int chunkDiv, int modSkip)
    {
        Key = key;
        Iv = iv;
        IvHexUpper = ivHexUpper;
        ChunkDiv = chunkDiv;
        ModSkip = modSkip;
    }

    /// <summary>
    /// 从运行时 32 位十六进制密钥串派生 AES-128-CBC 密钥、IV 与目录树抽样分块参数。
    /// </summary>
    public static PvfKeyMaterial FromKeyHex(string keyHex)
    {
        if (string.IsNullOrWhiteSpace(keyHex))
            throw new ArgumentException("PVF key hex cannot be empty.", nameof(keyHex));

        string trimmed = keyHex.Trim();
        byte[] keyBytes;
        try
        {
            keyBytes = Convert.FromHexString(trimmed);
        }
        catch (Exception ex)
        {
            throw new ArgumentException("PVF key hex must be a valid 32-character hexadecimal string.", nameof(keyHex), ex);
        }

        if (keyBytes.Length != 16)
            throw new ArgumentException("PVF AES-128 key must decode to exactly 16 bytes (32 hex chars).", nameof(keyHex));

        byte[] ivBytes = MD5.HashData(Encoding.ASCII.GetBytes(trimmed));
        string ivHexUpper = Convert.ToHexString(ivBytes);
        int iv0 = (sbyte)(byte)ivHexUpper[0];
        int iv1 = (sbyte)(byte)ivHexUpper[1];
        int chunkDiv = (iv0 % 20) + 10;
        int modSkip = (iv1 % 10) + 3;
        if (chunkDiv <= 0) chunkDiv = 1;
        if (modSkip <= 0) modSkip = 1;

        return new PvfKeyMaterial(keyBytes, ivBytes, ivHexUpper, chunkDiv, modSkip);
    }
}

/// <summary>
/// Citris 60 原版加密 Script.pvf 与标准 GUID 头 Script.pvf 双向无损转换器与流式嗅探模块。
/// 保证客户端（DNF.exe + Citris.dll）与服务端（Citris60.Server）可直接共用同一份原版客户端 PVF，并支持零损互转。
/// </summary>
public static class PvfConverter
{
    private static readonly byte[] CitrisHeaderPrefix40 = Convert.FromHexString(
        "4251C77DB659F2B7C7411A4BDB2252435118F78737A7A3004DB6C38B6A822BC3666F65616C673AAB");

    private const uint CitrisHeaderTrailerU32 = 0x06CB0004u;

    private static ReadOnlySpan<byte> FoealgMagic => "foealg"u8;

    /// <summary>
    /// 仅读取文件前 128 字节快速探测 PVF 容器格式与元数据，无需加载整个 90MB 文件。
    /// </summary>
    public static bool TryInspectFile(
        string path,
        out PvfContainerFormat format,
        out uint fileCount,
        out string guid,
        PvfKeyMaterial? keyMaterial = null)
    {
        format = PvfContainerFormat.Unknown;
        fileCount = 0;
        guid = string.Empty;

        if (string.IsNullOrWhiteSpace(path) || !File.Exists(path))
            return false;

        try
        {
            using var fs = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            long totalLen = fs.Length;
            if (totalLen < 24)
                return false;

            Span<byte> head = stackalloc byte[(int)Math.Min(totalLen, 320)];
            int got = fs.Read(head);
            head = head[..got];
            return TryInspectSpan(head, totalLen, out format, out fileCount, out guid, keyMaterial);
        }
        catch
        {
            return false;
        }
    }

    public static bool TryInspectSpan(
        ReadOnlySpan<byte> head,
        long totalArchiveLength,
        out PvfContainerFormat format,
        out uint fileCount,
        out string guid,
        PvfKeyMaterial? keyMaterial = null)
    {
        format = PvfContainerFormat.Unknown;
        fileCount = 0;
        guid = string.Empty;

        if (head.Length < 20 || totalArchiveLength < 20)
            return false;

        uint stdGuidLen = System.Buffers.Binary.BinaryPrimitives.ReadUInt32LittleEndian(head);
        if (stdGuidLen is > 0 and <= 256 && 20 + (int)stdGuidLen <= head.Length)
        {
            int metaOff = 4 + (int)stdGuidLen;
            uint treeLen = System.Buffers.Binary.BinaryPrimitives.ReadUInt32LittleEndian(head.Slice(metaOff + 4, 4));
            uint cnt = System.Buffers.Binary.BinaryPrimitives.ReadUInt32LittleEndian(head.Slice(metaOff + 12, 4));
            if (treeLen > 0 && (treeLen % 4) == 0 && cnt > 0 && 20L + stdGuidLen + treeLen <= totalArchiveLength)
            {
                format = PvfContainerFormat.StandardGuid;
                fileCount = cnt;
                guid = Encoding.ASCII.GetString(head.Slice(4, (int)stdGuidLen));
                return true;
            }
        }

        if (head.Length >= 64 && totalArchiveLength >= 80)
        {
            PvfKeyMaterial km = keyMaterial ?? PvfKeyMaterial.CitrisDefault;
            using var aes = Aes.Create();
            aes.Key = km.Key;
            byte[] hdr = aes.DecryptCbc(head[..64], km.Iv, PaddingMode.None);
            if (hdr.AsSpan(0x20, 6).SequenceEqual(FoealgMagic))
            {
                uint cGuidLen = BinaryHelpers.RdU32(hdr, 0x28);
                uint cTreeLen = BinaryHelpers.RdU32(hdr, 0x30);
                uint cFileCount = BinaryHelpers.RdU32(hdr, 0x34);
                int guidPad = Align16((int)cGuidLen);
                long treePad = Align16Long(cTreeLen);
                if (cGuidLen is > 0 and <= 256 && cTreeLen > 0 && (cTreeLen % 4) == 0 && cFileCount > 0 &&
                    64L + guidPad + treePad <= totalArchiveLength)
                {
                    format = PvfContainerFormat.CitrisEncrypted;
                    fileCount = cFileCount;
                    if (64 + guidPad <= head.Length)
                    {
                        byte[] decGuid = aes.DecryptCbc(head.Slice(64, guidPad), km.Iv, PaddingMode.None);
                        guid = Encoding.ASCII.GetString(decGuid, 0, (int)cGuidLen);
                    }
                    return true;
                }
            }
        }

        return false;
    }

    /// <summary>
    /// 解密 Citris 原版加密 PVF 的 64B 头部、GUID 与分块 AES 目录树，供 PvfReader 内存直读或转换器复用。
    /// </summary>
    internal static bool TryDecryptCitrisHeaderAndTree(
        byte[] archive,
        out string guid,
        out uint d4,
        out uint treeKey,
        out uint fileCount,
        out byte[] innerEncryptedTree,
        out int bodyBase,
        out string error,
        PvfKeyMaterial? keyMaterial = null)
    {
        guid = string.Empty;
        d4 = 0;
        treeKey = 0;
        fileCount = 0;
        innerEncryptedTree = [];
        bodyBase = 0;
        error = string.Empty;

        if (archive.Length < 80)
        {
            error = "citris header truncated";
            return false;
        }

        PvfKeyMaterial km = keyMaterial ?? PvfKeyMaterial.CitrisDefault;
        using var aes = Aes.Create();
        aes.Key = km.Key;

        byte[] hdr = aes.DecryptCbc(archive.AsSpan(0, 64), km.Iv, PaddingMode.None);
        if (!hdr.AsSpan(0x20, 6).SequenceEqual(FoealgMagic))
        {
            error = "guid header invalid";
            return false;
        }

        uint guidLen = BinaryHelpers.RdU32(hdr, 0x28);
        d4 = BinaryHelpers.RdU32(hdr, 0x2C);
        uint treeLen = BinaryHelpers.RdU32(hdr, 0x30);
        fileCount = BinaryHelpers.RdU32(hdr, 0x34);
        treeKey = BinaryHelpers.RdU32(hdr, 0x38);

        if (guidLen == 0 || guidLen > 256)
        {
            error = "citris guid length invalid";
            return false;
        }

        int guidPadded = Align16((int)guidLen);
        long treePaddedLong = Align16Long(treeLen);
        if (treeLen == 0 || (treeLen % 4) != 0 || fileCount == 0 ||
            treePaddedLong > int.MaxValue ||
            64L + guidPadded + treePaddedLong > archive.Length)
        {
            error = "citris tree header invalid";
            return false;
        }

        int treePadded = (int)treePaddedLong;
        byte[] guidPlain = aes.DecryptCbc(archive.AsSpan(64, guidPadded), km.Iv, PaddingMode.None);
        int actualGuidLen = (int)guidLen;
        while (actualGuidLen > 0 && guidPlain[actualGuidLen - 1] == 0)
            actualGuidLen--;
        guid = Encoding.ASCII.GetString(guidPlain, 0, actualGuidLen);

        int treeOffset = 64 + guidPadded;
        byte[] treeBlock = new byte[treePadded];
        Buffer.BlockCopy(archive, treeOffset, treeBlock, 0, treePadded);
        TransformCitrisTreeInPlace(aes, km, treeBlock, encrypt: false);

        if (treePadded == (int)treeLen)
        {
            innerEncryptedTree = treeBlock;
        }
        else
        {
            innerEncryptedTree = new byte[treeLen];
            Buffer.BlockCopy(treeBlock, 0, innerEncryptedTree, 0, (int)treeLen);
        }

        bodyBase = treeOffset + treePadded;
        return true;
    }

    /// <summary>
    /// 在内存中执行 PVF 双向无损转换（支持自动识别输入格式并互转）。
    /// </summary>
    public static bool ConvertBytes(
        byte[] inputArchive,
        PvfConvertTarget target,
        out byte[] outputArchive,
        out PvfContainerFormat sourceFormat,
        out PvfContainerFormat targetFormat,
        out string message,
        PvfKeyMaterial? keyMaterial = null)
    {
        outputArchive = [];
        sourceFormat = PvfContainerFormat.Unknown;
        targetFormat = PvfContainerFormat.Unknown;

        if (inputArchive is null || inputArchive.Length < 24)
        {
            message = "输入 PVF 数据长度无效。";
            return false;
        }

        if (!TryInspectSpan(inputArchive.AsSpan(0, Math.Min(inputArchive.Length, 320)), inputArchive.Length,
                out sourceFormat, out _, out _, keyMaterial))
        {
            message = "无法识别输入 PVF 头部格式（既不是标准 GUID 头，也不是受支持的客户端加密头）。";
            return false;
        }

        targetFormat = target switch
        {
            PvfConvertTarget.StandardGuid => PvfContainerFormat.StandardGuid,
            PvfConvertTarget.CitrisEncrypted => PvfContainerFormat.CitrisEncrypted,
            _ => sourceFormat == PvfContainerFormat.CitrisEncrypted
                ? PvfContainerFormat.StandardGuid
                : PvfContainerFormat.CitrisEncrypted,
        };

        if (sourceFormat == targetFormat)
        {
            outputArchive = (byte[])inputArchive.Clone();
            message = $"输入 PVF 已是目标格式（{FormatLabel(targetFormat)}），已原样复制（{outputArchive.Length:N0} 字节）。";
            return true;
        }

        return targetFormat == PvfContainerFormat.StandardGuid
            ? ConvertCitrisToStandard(inputArchive, out outputArchive, out message, keyMaterial)
            : ConvertStandardToCitris(inputArchive, out outputArchive, out message, keyMaterial);
    }

    /// <summary>
    /// 对磁盘上的 PVF 文件执行双向无损转换（支持原地覆盖写入，采用临时文件原子替换防止断电损坏）。
    /// </summary>
    public static bool ConvertFile(
        string inputPath,
        string outputPath,
        PvfConvertTarget target,
        out string message,
        PvfKeyMaterial? keyMaterial = null)
    {
        if (string.IsNullOrWhiteSpace(inputPath) || !File.Exists(inputPath))
        {
            message = $"输入 PVF 文件不存在: {inputPath}";
            return false;
        }

        if (string.IsNullOrWhiteSpace(outputPath))
        {
            message = "输出 PVF 路径不能为空。";
            return false;
        }

        byte[] inputBytes;
        try
        {
            inputBytes = File.ReadAllBytes(inputPath);
        }
        catch (Exception ex)
        {
            message = $"读取输入 PVF 失败: {ex.Message}";
            return false;
        }

        if (!ConvertBytes(inputBytes, target, out byte[] outputBytes, out var srcFmt, out var dstFmt, out message, keyMaterial))
            return false;

        try
        {
            string fullOut = Path.GetFullPath(outputPath);
            string? outDir = Path.GetDirectoryName(fullOut);
            if (!string.IsNullOrEmpty(outDir))
                Directory.CreateDirectory(outDir);

            string tempPath = fullOut + "." + Guid.NewGuid().ToString("N")[..8] + ".tmp";
            File.WriteAllBytes(tempPath, outputBytes);
            File.Move(tempPath, fullOut, overwrite: true);

            message = $"转换成功：{FormatLabel(srcFmt)} -> {FormatLabel(dstFmt)}（输入 {inputBytes.Length:N0} 字节，输出 {outputBytes.Length:N0} 字节）-> {fullOut}";
            return true;
        }
        catch (Exception ex)
        {
            message = $"写入输出 PVF 失败: {ex.Message}";
            return false;
        }
    }

    /// <summary>
    /// 将 Citris 客户端加密头 PVF 无损转换为标准 GUID 头 PVF。
    /// </summary>
    public static bool ConvertCitrisToStandard(
        byte[] citrisArchive,
        out byte[] standardArchive,
        out string message,
        PvfKeyMaterial? keyMaterial = null)
    {
        standardArchive = [];
        if (!TryDecryptCitrisHeaderAndTree(
                citrisArchive,
                out string guid,
                out uint d4,
                out uint treeKey,
                out uint fileCount,
                out byte[] innerEncryptedTree,
                out int bodyBase,
                out string err,
                keyMaterial))
        {
            message = $"解密 Citris PVF 头部失败: {err}";
            return false;
        }

        byte[] guidBytes = Encoding.ASCII.GetBytes(guid);
        int bodyLen = citrisArchive.Length - bodyBase;
        long totalSize = 4L + guidBytes.Length + 16L + innerEncryptedTree.Length + bodyLen;
        if (totalSize > Array.MaxLength)
        {
            message = "目标 PVF 大小超出单数组上限。";
            return false;
        }

        byte[] result = new byte[(int)totalSize];
        int cursor = 0;
        BinaryHelpers.WrU32(result, cursor, (uint)guidBytes.Length);
        cursor += 4;
        Buffer.BlockCopy(guidBytes, 0, result, cursor, guidBytes.Length);
        cursor += guidBytes.Length;

        BinaryHelpers.WrU32(result, cursor, d4);
        BinaryHelpers.WrU32(result, cursor + 4, (uint)innerEncryptedTree.Length);
        BinaryHelpers.WrU32(result, cursor + 8, treeKey);
        BinaryHelpers.WrU32(result, cursor + 12, fileCount);
        cursor += 16;

        Buffer.BlockCopy(innerEncryptedTree, 0, result, cursor, innerEncryptedTree.Length);
        cursor += innerEncryptedTree.Length;

        Buffer.BlockCopy(citrisArchive, bodyBase, result, cursor, bodyLen);

        // 立即通过 PvfReader 自检验证转换产物可读性
        var check = new PvfReader(result);
        if (!check.Ok || check.Count != (int)fileCount)
        {
            message = $"转换后自检未通过: {check.Error}";
            standardArchive = [];
            return false;
        }

        standardArchive = result;
        message = $"已将 Citris 客户端 PVF 转换为标准 GUID 头 PVF（条目数 {fileCount:N0}，GUID={guid}）。";
        return true;
    }

    /// <summary>
    /// 将标准 GUID 头 PVF（自动兼容经典内层加密与 0x81A79011 编辑器加密）无损转换为 Citris 客户端加密头 PVF。
    /// </summary>
    public static bool ConvertStandardToCitris(
        byte[] standardArchive,
        out byte[] citrisArchive,
        out string message,
        PvfKeyMaterial? keyMaterial = null)
    {
        citrisArchive = [];
        if (standardArchive.Length < 24)
        {
            message = "标准 PVF 文件长度不足。";
            return false;
        }

        uint guidLen = BinaryHelpers.RdU32(standardArchive, 0);
        if (guidLen == 0 || guidLen > 256 || 20 + (int)guidLen > standardArchive.Length)
        {
            message = "标准 PVF GUID 头部无效。";
            return false;
        }

        byte[] guidBytes = new byte[guidLen];
        Buffer.BlockCopy(standardArchive, 4, guidBytes, 0, (int)guidLen);

        int metaOff = 4 + (int)guidLen;
        uint d4 = BinaryHelpers.RdU32(standardArchive, metaOff);
        uint treeLen = BinaryHelpers.RdU32(standardArchive, metaOff + 4);
        uint treeKey = BinaryHelpers.RdU32(standardArchive, metaOff + 8);
        uint fileCount = BinaryHelpers.RdU32(standardArchive, metaOff + 12);
        int stdTreeOffset = metaOff + 16;

        if (treeLen == 0 || (treeLen % 4) != 0 || fileCount == 0 ||
            (long)stdTreeOffset + treeLen > standardArchive.Length)
        {
            message = "标准 PVF 目录树头部无效。";
            return false;
        }

        int stdBodyBase = stdTreeOffset + (int)treeLen;
        int bodyLen = standardArchive.Length - stdBodyBase;

        byte[] classicProbe = new byte[treeLen];
        Buffer.BlockCopy(standardArchive, stdTreeOffset, classicProbe, 0, (int)treeLen);
        for (int off = 0; off + 4 <= classicProbe.Length; off += 4)
            BinaryHelpers.WrU32(classicProbe, off, Ror6(BinaryHelpers.RdU32(classicProbe, off) ^ treeKey));

        byte[] classicEncryptedTree;
        byte[]? transcodedBody = null;
        uint classicTreeKey;
        bool wasVariant81 = false;

        if (PvfReader.Crc32(classicProbe, fileCount) == treeKey)
        {
            // 输入已是 60 版本原生 Classic 内层加密：零拷贝保持原目录树与文件体，确保 100% 字节级往返一致
            classicTreeKey = treeKey;
            classicEncryptedTree = new byte[treeLen];
            Buffer.BlockCopy(standardArchive, stdTreeOffset, classicEncryptedTree, 0, (int)treeLen);
        }
        else
        {
            // 输入是第三方编辑器（如 pvfUtility）导出的 0x81A79011 变体：自动重编码为 60 客户端原生 Classic 内层加密与逐文件 CRC32
            wasVariant81 = true;
            if (!TryTranscodeVariant81ToClassic(
                    standardArchive,
                    stdTreeOffset,
                    (int)treeLen,
                    treeKey,
                    fileCount,
                    stdBodyBase,
                    out classicEncryptedTree,
                    out transcodedBody,
                    out classicTreeKey,
                    out string transcodeErr))
            {
                message = $"重编码 0x81A79011 变体 PVF 失败: {transcodeErr}";
                return false;
            }
        }

        PvfKeyMaterial km = keyMaterial ?? PvfKeyMaterial.CitrisDefault;
        using var aes = Aes.Create();
        aes.Key = km.Key;

        // 1. 构造并加密 64B STHeader
        byte[] plainHeader = new byte[64];
        Buffer.BlockCopy(CitrisHeaderPrefix40, 0, plainHeader, 0, CitrisHeaderPrefix40.Length);
        BinaryHelpers.WrU32(plainHeader, 0x28, guidLen);
        BinaryHelpers.WrU32(plainHeader, 0x2C, d4);
        BinaryHelpers.WrU32(plainHeader, 0x30, treeLen);
        BinaryHelpers.WrU32(plainHeader, 0x34, fileCount);
        BinaryHelpers.WrU32(plainHeader, 0x38, classicTreeKey);
        BinaryHelpers.WrU32(plainHeader, 0x3C, CitrisHeaderTrailerU32);
        byte[] encHeader = aes.EncryptCbc(plainHeader, km.Iv, PaddingMode.None);

        // 2. 构造并加密 16B 对齐 GUID 块
        int guidPadded = Align16((int)guidLen);
        byte[] plainGuidBlock = new byte[guidPadded];
        Buffer.BlockCopy(guidBytes, 0, plainGuidBlock, 0, (int)guidLen);
        byte[] encGuidBlock = aes.EncryptCbc(plainGuidBlock, km.Iv, PaddingMode.None);

        // 3. 构造并按 Citris 分块抽样算法加密 16B 对齐目录树块
        int treePadded = (int)Align16Long(treeLen);
        byte[] treeBlock = new byte[treePadded];
        Buffer.BlockCopy(classicEncryptedTree, 0, treeBlock, 0, classicEncryptedTree.Length);
        TransformCitrisTreeInPlace(aes, km, treeBlock, encrypt: true);

        // 4. 拼接完整 Citris 客户端 PVF
        long outTotal = 64L + guidPadded + treePadded + bodyLen;
        if (outTotal > Array.MaxLength)
        {
            message = "目标 PVF 大小超出单数组上限。";
            return false;
        }

        byte[] result = new byte[(int)outTotal];
        Buffer.BlockCopy(encHeader, 0, result, 0, 64);
        Buffer.BlockCopy(encGuidBlock, 0, result, 64, guidPadded);
        Buffer.BlockCopy(treeBlock, 0, result, 64 + guidPadded, treePadded);
        if (transcodedBody is not null)
            Buffer.BlockCopy(transcodedBody, 0, result, 64 + guidPadded + treePadded, transcodedBody.Length);
        else
            Buffer.BlockCopy(standardArchive, stdBodyBase, result, 64 + guidPadded + treePadded, bodyLen);

        // 自检确认服务端直读与 Classic CRC32 校验 100% 通过
        var check = new PvfReader(result, km);
        if (!check.Ok || !check.IsCitrisEncrypted || !check.IsClassic || check.Count != (int)fileCount)
        {
            message = $"生成 Citris PVF 自检未通过: {check.Error}";
            citrisArchive = [];
            return false;
        }

        citrisArchive = result;
        string guidText = Encoding.ASCII.GetString(guidBytes);
        message = wasVariant81
            ? $"已将 0x81A79011 变体 PVF 重编码并加密为 Citris 客户端原生 PVF（条目数 {fileCount:N0}，GUID={guidText}）。"
            : $"已将标准 GUID 头 PVF 无损转换为 Citris 客户端加密 PVF（条目数 {fileCount:N0}，GUID={guidText}）。";
        return true;
    }

    private static bool TryTranscodeVariant81ToClassic(
        byte[] standardArchive,
        int stdTreeOffset,
        int treeLen,
        uint oldTreeKey,
        uint fileCount,
        int stdBodyBase,
        out byte[] classicEncryptedTree,
        out byte[] classicBody,
        out uint classicTreeKey,
        out string error)
    {
        classicEncryptedTree = [];
        classicBody = [];
        classicTreeKey = 0;
        error = string.Empty;

        byte[] plainTree = new byte[treeLen];
        Buffer.BlockCopy(standardArchive, stdTreeOffset, plainTree, 0, treeLen);
        for (int off = 0; off + 4 <= plainTree.Length; off += 4)
            BinaryHelpers.WrU32(plainTree, off, Ror6(BinaryHelpers.RdU32(plainTree, off) ^ 0x81A79011u ^ oldTreeKey));

        int bodyLen = standardArchive.Length - stdBodyBase;
        byte[] newBody = new byte[bodyLen];
        Buffer.BlockCopy(standardArchive, stdBodyBase, newBody, 0, bodyLen);

        var writtenSlices = new Dictionary<uint, (int Padded, uint Number)>();
        int tc = 0;
        for (uint idx = 0; idx < fileCount; idx++)
        {
            if (tc + 8 > plainTree.Length)
            {
                error = "目录树条目被截断";
                return false;
            }

            uint number = BinaryHelpers.RdU32(plainTree, tc);
            uint pathLen = BinaryHelpers.RdU32(plainTree, tc + 4);
            tc += 8;
            if (pathLen == 0 || pathLen > 4096 || tc + (int)pathLen + 12 > plainTree.Length)
            {
                error = $"第 {idx} 项虚拟路径长度非法 ({pathLen})";
                return false;
            }

            tc += (int)pathLen;
            uint tail0 = BinaryHelpers.RdU32(plainTree, tc);
            uint oldTail1 = BinaryHelpers.RdU32(plainTree, tc + 4);
            uint tail2 = BinaryHelpers.RdU32(plainTree, tc + 8);

            if (tail0 == 0)
            {
                uint emptyCrc = PvfReader.Crc32(ReadOnlySpan<byte>.Empty, number);
                BinaryHelpers.WrU32(plainTree, tc + 4, emptyCrc);
            }
            else
            {
                int padded = ((int)tail0 + 3) & ~3;
                if ((long)tail2 + padded > bodyLen)
                {
                    error = $"第 {idx} 项数据区越界 (offset={tail2}, padded={padded})";
                    return false;
                }

                byte[] plainEntry = new byte[padded];
                Buffer.BlockCopy(standardArchive, stdBodyBase + (int)tail2, plainEntry, 0, padded);
                for (int off = 0; off < padded; off += 4)
                {
                    uint v = BinaryHelpers.RdU32(plainEntry, off) ^ oldTail1 ^ 0x81A79011u;
                    BinaryHelpers.WrU32(plainEntry, off, Ror6(v));
                }

                uint newTail1 = PvfReader.Crc32(plainEntry, number);
                BinaryHelpers.WrU32(plainTree, tc + 4, newTail1);

                if (!writtenSlices.ContainsKey(tail2))
                {
                    for (int off = 0; off < padded; off += 4)
                    {
                        uint encWord = Rol6(BinaryHelpers.RdU32(plainEntry, off)) ^ newTail1;
                        BinaryHelpers.WrU32(newBody, (int)tail2 + off, encWord);
                    }
                    writtenSlices[tail2] = (padded, number);
                }
            }

            tc += 12;
        }

        for (int pad = tc; pad < plainTree.Length; pad++)
            plainTree[pad] = 0;

        classicTreeKey = PvfReader.Crc32(plainTree, fileCount);
        classicEncryptedTree = new byte[treeLen];
        for (int off = 0; off + 4 <= plainTree.Length; off += 4)
        {
            uint encWord = Rol6(BinaryHelpers.RdU32(plainTree, off)) ^ classicTreeKey;
            BinaryHelpers.WrU32(classicEncryptedTree, off, encWord);
        }

        classicBody = newBody;
        return true;
    }

    private static void TransformCitrisTreeInPlace(Aes aes, PvfKeyMaterial km, byte[] paddedTree, bool encrypt)
    {
        int paddedLen = paddedTree.Length;
        if (paddedLen == 0) return;

        uint chunkSize = (((uint)paddedLen / (uint)km.ChunkDiv) + 15u) & ~15u;
        if (chunkSize == 0)
            chunkSize = 16u;

        int offset = 0;
        uint chunkIndex = 0;
        while (offset < paddedLen)
        {
            int curLen = (int)Math.Min(chunkSize, (uint)(paddedLen - offset));
            if ((chunkIndex % (uint)km.ModSkip) == 0)
            {
                Span<byte> slice = paddedTree.AsSpan(offset, curLen);
                byte[] transformed = encrypt
                    ? aes.EncryptCbc(slice, km.Iv, PaddingMode.None)
                    : aes.DecryptCbc(slice, km.Iv, PaddingMode.None);
                transformed.CopyTo(slice);
            }
            offset += curLen;
            chunkIndex++;
        }
    }

    public static string FormatLabel(PvfContainerFormat format) => format switch
    {
        PvfContainerFormat.StandardGuid => "标准 GUID 头 PVF",
        PvfContainerFormat.CitrisEncrypted => "Citris 客户端加密头 PVF",
        _ => "未知格式",
    };

    private static int Align16(int value) => (value + 15) & ~15;
    private static long Align16Long(uint value) => ((long)value + 15L) & ~15L;
    private static uint Ror6(uint v) => (v >> 6) | (v << 26);
    private static uint Rol6(uint v) => (v << 6) | (v >> 26);
}
