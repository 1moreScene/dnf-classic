# 复活币补充和倒计时购买

主背包空间 0 的固定槽 1 保存角色复活币余额。补充道具、商城购买和用币复活分别使用命令 32、67、44。通知 32 表示角色生死，按包类型与同号命令的应答区分。全队和个人限额见[地下城复活币与团灭回城](revival-server.md)。

## 物品和入口

| 注册号 | 名称 | `stackable/` 下的 STK | 类型及参数 | 命令 32 效果 | 每件补充 |
| --- | --- | --- | --- | --- | --- |
| 42 | 复活币 | `cash/coin_general.stk` | `[waste] 0` | 21 | 1 枚 |
| 7180 | 贺年币 | `event/newyear/coin_newyear.stk` | `[waste] 1` | 13 | 1 枚 |
| 7181 | 硬币册 | `event/newyear/coin_book.stk` | `[waste] 1` | 13 | 5 枚 |

1. 右键 `974D8D` 和快捷键 `44F593 / A51010` 汇入 `48A720 → 48A400`。先过 `4C73F0` 的角色条件、`4C7448..4C74A8` 的塔内道具限制和冷却。`48A520` 调虚表 +C4，`47D840 → 47D902..47D91F` 对上述三个编号返回 1。
2. `48A571..48A57E` 保留用户选中的实体槽。进入 `489040` 后，`489129..489159 → 4891B3` 对 `1C0C、1C0D、2A` 发命令 32，正文仅含槽号 u16。其余一般消耗品走 `48915B` 命令 47。`5AACD0 → 486370` 查首堆并要求城镇的路径用于经验书等其他道具。重复堆叠时补币只扣所选堆。
3. 参考服 `PermanentItemHandlers.cs` 第 14 至 68 行排除加载中和死亡的本人，按真实槽和物品读取规则。`EquipmentAndConsumableRules.cs` 第 511 至 515 行给出表中三种面值。频道在城镇或已载入的房间核实资格，复用同一库存锁、到期、职业和等级检查。补充余额本身不消耗地下城复活次数。
4. 成功应答由 `415E24..415E44` 读取槽号、效果、增量和附加值，`415EBF` 按返回槽扣一件。参考服第 75 至 105、141 至 152 行随后发通知 14，更新槽 1。客户端和频道分别更新主背包、快捷格和加载资料，换房校验 `936050` 包含三项货币。

## 一枚复活币的点券交易

- `A94EA3 → A90F70..A90FE3` 从 `etc/newcashshop.etc` 的 `[coin]` 分类移出脚本顺序的末件。此版为 `100004 1 1 0 0 150`，即物品 1、数量 1、金币 0、胜点 0、点券 150。多人各自读取本人的点券和币余额。城镇[商城](cash-shop.md)仍只列多枚商品。
- `A90FC9 → 8B2370(1)` 读商品 +30，报价写入 `1068B88`。`AA0359 → 410090(1C)` 与价格函数都读取 `108BDD8` 所指对象 +338。活动开启时，`8B2392..8B239B` 乘 `D156D4` 的 0.8，价格 120，对应倒计时图第 43 帧。参考服 `CashShopHandlers.cs` 第 145 行按目录原价扣款，未确认本版的折扣活动下发。第 37 帧印有 100，与实际 150 不同。项目按原词条 248 显示当前目录售价，未开启折扣。
- `952A10` 查询动作键。`94E740..94E76F` 检查本人死亡并经 `108C6F4 → +20 → +4 → 虚表 +34` 读余额。有币时 `94E77F → 489370` 发 44。无币时 `94E787` 比较点券与报价，`A89110` 检查未决交易和 `A9FEB0` 的次数上限。组队中本人先阵亡、仍有队友存活时也可购买。保护失败、两塔、清场、超时、没有死亡确认或正在等待复活应答时不开放。
- `952AA0` 有条件调用 139 号问答窗，另有 `952AC3` 直达 `94E740` 的分支。原版没有证据表明每次购买都强制确认。项目在扣点券前统一用原词条 60148、23058 和 248 确认商品与价格。关闭、取消、队友已救活、已回城或其他条件失效均不提交。提交后等待应答，避免重复扣款。
- 商品初始化 `8C4D80 → 8C16C0` 设置 +18 为 FF、+22 为 0、+58 为 -2。`A90FC0 → 8C0F40` 将这些字段保留到倒计时商品。`A89169` 按 +58 选择命令，`A891D7..A89256` 经 `B3CA20 / B3CB00` 发 67，单件正文 `00 01 FF 00` 后接货号 u32。按 `CitrisCompat.cs` 第 1113 至 1131 行处理 8 字节及补零到 16 字节的正文。
- 频道核实本人、租约、房间、货号、默认支付、零期限、无附选、可用次数和空余额，再按频道目录扣该账号点券。参考服 `CashShopHandlers.cs` 第 105 至 145 行及 `CharacterStore.Trade.cs` 第 540 至 554 行要求扣款和余额从零增加同时成功。点券不足回 11，失效请求不发余额变更。
- 成功时先向付款者发 14 和 53/1，再回复 67。最后一行按 `419244..41928F` 及 `CitrisCompat.cs` 第 1237 至 1264 行补齐无赠品标记 `FFFFFFFF 00000000`。检查 `4190CC` 的成功回包以及 `489370` 的直接调用点 `94E77F`、`955209` 后，未找到购买成功自动发 44 的证据。项目保留新币，等玩家再次按复活键。

## 账目与复核

`CharacterStore.Core.cs` 第 361 行给出余额范围 0 至 2147483647。包含物品 1 的礼包、普通商城、商城赠礼提取和售货机均需遵守上界，溢出时整笔撤销。赠礼见 `CharacterStore.Mail.cs` 第 613 至 622 行。每日免费领取使用独立命令 220，此处没有新增领取入口。

`tests/test_revival_items.py` 用 Unicorn 运行原资格、槽号写包、两档报价和倒计时购买写包。隔离 MySQL 和频道覆盖 32、67、44、余额上界、回滚、组队付款和新余额换房。离屏输入使用项目宽屏客户端。这里的原版证据限于静态调用和隔离指令执行，未连接原服实测。

```sh
cargo build --locked --offline -p dnf-client -p dnf-server --bins
DNF_TEST_PEER_TIMEOUT=150 DNF_TEST_UI_TIMEOUT=150 PYTHONPATH=tools:tests .venv/bin/python -m unittest -v test_revival_items test_item_use.Town.test_revival test_item_use.Town.test_town_shortcut test_booster.BoosterSession.test_coins test_cash_shop.CashShop.test_gift test_cash_shop.CashShop.test_basket test_cash_shop.CashShop.test_shop_window
```

## 本机版本

地址为 `raw-exe/DNF.exe` 的虚拟地址。脚本使用 Citris-60 版本 50325。下表的参考服相对路径位于 `Citris60-Server-src-20261206.zip` 内的 `Citris60-Server/src/Citris60.Server/`。

| 文件 | SHA-256 |
| --- | --- |
| raw-exe/DNF.exe | 93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a |
| Citris-60/Script.pvf | 5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230 |
| Rules/Items/EquipmentAndConsumableRules.cs | 6883b5443f5de146a737b9cee47cf55d4422df2f28f2fb7f1164cc4d4e695cfc |
| Handlers/Items/PermanentItemHandlers.cs | 891ec23574f96b3a737bbdefde7b5b0daa05faefc31b54d7a2a4ac8e68aae2f2 |
| Handlers/Items/CashShopHandlers.cs | 1ee81352400ec5950555d5406d9cd9e560066bd792530696b81bd28ced0afba1 |
| Proto/Core/CitrisCompat.cs | 72fb2c65dfcb1940fc649f17df28e7d6289a3b16e3d42a6539e77812e0472ee3 |
| Data/CharacterStore.Core.cs | 4bc521324267f20ba92c8be6a782906c5a731e7a32bd412c2d520d0d280181cd |
| Data/Inventory/CharacterStore.Trade.cs | 75a6c9dbe5ffa0425687d3226114b123a6e2dd9a96c40aae81ef7c08e897d62d |
| Data/Social/CharacterStore.Mail.cs | 7d411a39b41b61ef7d2191957a617803314d2db15ace8dd9b05f2cf7a702cd28 |
