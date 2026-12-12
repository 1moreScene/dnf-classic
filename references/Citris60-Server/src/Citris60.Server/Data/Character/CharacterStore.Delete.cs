namespace Citris60.Server;

/// <summary>
/// 角色删除与拍卖行在途校验、邮件及已结清托管单联动清理（对应 C++ data/character_delete.cpp）。
/// </summary>
public sealed partial class CharacterStore
{
    public bool Delete(long accountId, long characterId, ushort slot, ReadOnlySpan<byte> rawName)
    {
        if (accountId <= 0 || characterId <= 0 || slot >= 16 ||
            !TryDecodeCharacterNameInput(rawName, out string storedName))
        {
            return false;
        }
        return DeleteWithStoredName(accountId, characterId, slot, storedName);
    }

    public bool Delete(long accountId, long characterId, ushort slot, string name)
    {
        if (accountId <= 0 || characterId <= 0 || slot >= 16 ||
            !TryDecodeCharacterNameInput(name, out string storedName))
        {
            return false;
        }
        return DeleteWithStoredName(accountId, characterId, slot, storedName);
    }

    private bool DeleteWithStoredName(long accountId, long characterId, ushort slot, string storedName)
    {
        lock (_mutex)
        {
            if (_db is null || !EnsureAuctionSchemaLocked() || !EnsureMailSchemaLocked())
                return false;

            using var tx = BeginWrite();
            if (!tx.Ok)
                return false;

            {
                using var owner = Prepare(
                    "SELECT 1 FROM characters WHERE account_id=?1 AND character_id=?2 AND slot_index=?3 " +
                    "AND name=?4 COLLATE BINARY AND NOT EXISTS(SELECT 1 FROM auction_escrow WHERE closed=0 AND (seller=?2 OR bidder=?2));");
                if (!owner.IsValid)
                    return false;
                owner.BindInt64(1, accountId);
                owner.BindInt64(2, characterId);
                owner.BindInt(3, slot);
                owner.BindText(4, storedName);
                if (!owner.StepRow())
                    return false;
            }

            ReadOnlySpan<string> statements =
            [
                "DELETE FROM character_mail WHERE character_id=?1;",
                "DELETE FROM auction_escrow WHERE seller=?1 AND closed=1;",
                "DELETE FROM characters WHERE character_id=?1;",
            ];

            foreach (string sql in statements)
            {
                using var remove = Prepare(sql);
                if (!remove.IsValid)
                    return false;
                remove.BindInt64(1, characterId);
                if (!remove.StepDone())
                    return false;
            }

            return Changes() == 1 && tx.Commit();
        }
    }
}
