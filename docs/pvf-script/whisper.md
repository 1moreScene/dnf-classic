# 悄悄话

城镇和地下城共用[聊天输入栏](../resources/chatting.md)。按 Enter 输入 `/w 角色名 正文`，或在玩家菜单选定收件人后输入正文。收到悄悄话后可用 `/r 正文` 回复上次来信人。大小写均可。Tab 清除收件人并保留草稿，空白编辑框按 Backspace 也可取消收件人。发送或关闭后再打开时沿用收件人。跨频道按角色名投递，无需同屏或先加为好友。

## 固定版本与依据

- 本地 `raw-exe/DNF.exe`，映像基址 `0x400000`，SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。复核方式见 [exe_disasm.py](../../tools/exe_disasm.py) 和 [test_whisper.py](../../tests/test_whisper.py)。地址均为该映像的虚拟地址。
- 本地 `Citris60-Server-src-20261206.zip` 中 `Citris60-Server/src/Citris60.Server/Handlers/Core/SocialAndMegaphoneHandlers.cs`，SHA-256 为 `e04fb61286b75a2594ab5b00852bf74ae7e9055424b2132bf2ac910fcf5ceb97`。同目录工程的 `Data/Social/CharacterStore.Social.cs` 为 `4d394fa372d77c183c44b13c138a36eaf03117395714bfff30c16217c077b056`。
- 原版中文编号词条 `dnf-client/native/ui-numbered-zh.str`，SHA-256 为 `dc75986309fdc56842ceb183fb34debe475189cce1c741a868d09161ba6cd52e`。沿用原字体、聊天图集和已挂载的语言包，无新增 PVF 标签。

| 原地址 | 调用与数据 |
| --- | --- |
| A6DE62..A6DE8C、A6F398..A6F3C5 | 玩家菜单将输入频道切为 0，A58DD0 进入编辑，A5A6B0 设定收件人。A64416 和 A58DD0 清正文、切焦点，没有清空 +1DC 的收件人。 |
| A5CB0F..A5CD38、A5BB25..A5BB98 | 识别带尾空格的 /w、/W、/r、/R 和词条 321、322。姓名和正文之间再读一处空格。收件人 +1DC 与最近来信人 +970 独立。悄悄话有发言者时更新 +970，自己的回显和发言错误都不覆盖它。无来信人时使用类别 27、词条 323。 |
| A5A8E0..A5A952、A67BE2..A67C77、A680BF..A680E9、A68200..A68250 | 用 276 生成收件人文字，按字体实测宽度扣减原 475 像素编辑区，颜色 FF9BC8E6。Tab 清除收件人并交还正文。空框按退格清除收件人。宽屏跟随输入栏偏移。 |
| 58BA90、58BAC4、A593A0..A594AC、A6398B..A63A04 | 喇叭写 +1D8 的模式 4 或 5，+1DC 仍是原收件人。发送时先判收件人，存在时发类型 1。取消收件人后恢复喇叭的 13 或 14。A58E17..A58E59 再开编辑时复位喇叭模式。 |
| A63940..A63B48、A632AE、A63437..A634B9 | 先取目标，按名查不到本地角色时写 0xffff。命令 17 依次写类型 u8、目标 UID u16、零 u32、正文、收件人名。两段字符串都带 u32 字节数。无名时最后写零长度，Citris 2009 不附加大区号。 |
| A633E6..A6352E、A63713、A62AE6..A62B00、A62D6D、A62BE3、A62850 | 发出后用 284 和 FFABFFA9 写入本地记录。再走聊天接收函数时跳过本机重复历史，仍以本机角色查找本地气泡。 |
| 438438[65] → 427594..4277A9、A62A60、A5D4F0、A5BD20 | 通知 65 顺序为类型、状态、姓名、正文。成功时以 UID 0 和发送人姓名接收。不在对方屏幕查找发件人的头顶气泡。类型 1 的错误 90 单独取 6424，其余非零错误包含 1 和 77 均用 328 插入目标姓名，走类别 27。类型 33 另走独立对话窗口，不写入悄悄话分页。 |
| A62D4D → A5D4F0、A5D506、A5D511 → 4498C0 | 来信经 A5BD20 入队，再播放 EBC46C 的 `CHAT_MESSAGE`。A5BA70 将默认色交给 A59100，根据 1、7 得到 FFABFFA9。发件人本地回显和错误提示直接入队，没有来信提示音。 |
| A5AEDE、A5B151、572970 | 这两处名单检索分别属于组队和交易命令。沿 427114、427594、A62A60 未见给全部公开发言套用双向黑名单的依据。 |

## 服务端

[收发协议](../../crates/protocol/src/chat/whisper.rs)与[私聊分发](../../crates/server/src/whisper.rs)采用 Handle_CHAT 第 43 至 177 行的顺序。上行私聊类型 1、7、33 先于解散公会、管理命令和公开发言分流，7 下行规范为 1。消息体最多 255 字节，姓名字段最多 30 字节，允许末尾正常的块对齐零填充。发送端沿用项目角色名编码上限 29 字节。

目标名不为空时查全服在线角色并精确匹配。空名才按同频道角色 UID 查找。发件人由当前连接选定的角色决定。成功仅通知收件人。离线或无法投递时只给发件人回错误 1。黑名单按 [PrivateChatBlocked](../../crates/server/src/blacklist.rs) 收发双向检查角色与账号，命中时只给发件人回 77。GM 例外只作用于被登记的角色。查询前释放连接目录锁，查询后重新核对角色和 UID，避免把消息投到重登后的新连接。收件人与好友名单共用[首次入城后的在线判定](../../crates/server/src/world.rs)，消息跟随所选角色的连接队列，正常进入地下城后仍可接收。没有离线补发。

项目沿用现有的服务端发言限频。为防止分次输入泄漏正文，缺少回复对象时保留整条草稿，到 Enter 才消费并提示 323。原始 A5CCF5 在识别前缀时就清空。多重频道前缀保留在编辑框内。独立类型 33 的聊天窗口、发送历史上下键和未读闪烁不在本次输入栏实现内。

## 提示音

原版 `audio.xml` 第 10679 行指定 `sounds/ui/chat.wav`。从 Citris-60 的 `SoundPacks/sounds_ui.npk`（SHA-256 为 `6f3863f4797d1def4a3e71cabe3245efc118db14d27f23ddd99cc05a32601cc2`）选取索引 22，原样保留 29412 字节，正文 SHA-256 为 `bf109e7bca087d77a339462198820ce51b89e132f3e826f0dfe2b66124de95fa`。[频道声音构建](../../tools/audio_resources.py)单独生成 `dnf-client/SoundPacks/chatting_sounds_ui.npk`，由 `dnf-client/channel-audio.json` 挂载，原频道按钮包不变。[资源重建](../resources/rebuild.md)同时保留选取序号、挂载清单和产物摘要。

## 回归

- `cargo test -p dnf-protocol --lib chat::tests` 覆盖编码、命令字段、零填充、空姓名、错误和类型隔离。
- `cargo test -p dnf-client --lib whisper_edit_and_reply` 检查实际编辑框、854×480 离屏渲染、输入法矩形、逐字输入、回复对象和换场后的投递范围。
- `python tests/test_whisper.py NativeWhisper -v` 隔离执行原版指令，写包、词条、排版和入队边界使用替身。没有连接原版在线服务。
- 在项目专用测试 MySQL 运行时，`DNF_MYSQL_TEST=1 python tests/test_whisper.py WhisperNetwork -v` 使用独立库、回环 TLS 连接与正式服务端。检查跨频道、空名同频道、第三方隔离、黑名单双向、解除、GM 例外和离线。
- `python tests/test_chat_input.py ChatInput.test_whisper_reply ChatInput.test_whisper_no_sender ChatInput.test_unavailable_shortcuts -v` 走正式客户端和临时频道。双客户端用例核对两端记录、称呼与气泡。单机回环不能替代跨设备及原版全程现场对照。
