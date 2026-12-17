# 正式角色会话、动态属性和 HP/MP 对等更新

本轮将正式 `CharacterFlow` 的数值所有权接到 `ActiveCharacter`：属性、成长、当前 HP/MP、恢复小数及通知时钟属于实际职业执行器。HUD 和个人信息通过借用的 `PlayerStatus` 读取同一状态；界面重建、I/M 开关和拖动不创建另一份数值。装扮加成见[穿戴资料](../pvf-script/equipment.md)。

## 数据和生命周期

- 选择并确认入场后，合并本机 USERINFO 子类型零的身份、进度及子类型一的 83 字节属性段和技能等级。只在第一次创建时初始化当前 HP/MP。通知顺序、转职位、旧详情和重进验证见[等级、转职与城镇属性同步](character-growth-session.md)。
- 网络工作线程持续读取频道通知；同步等待和空闲轮询共用持久接收缓冲，TCP 半帧不会因超时或切换读取模式丢失。通知按线顺序交给主线程。
- 后续 USERINFO0 和 PROGRESS 按实际等级或转职变化重算公共成长，USERINFO1 安装完整属性并刷新速度、受击及技能使用等公共消费者。死亡状态及恢复时钟保留。当前 HP/MP 按[完整属性生效时的规则](experience.md#完整属性生效时刷新当前值)更新。
- 城镇由虚拟角色推进移动，面板仍读取穿戴后的属性和当前值。战斗角色在地下城逐帧执行公共自动恢复及 HP/MP 延迟通知。控制端输出进入 NUDP，收到 0C/0D 进入同一公共 HP/MP 接收入口，不回送。场景切换与计时见[装备效果的城镇边界](../pvf-script/equipment-effects.md#城镇与地下城)。
- 返回选角、断线和换角色释放活动对象、窗口数据、网络成员及可靠队列。频道保留账号授权和 NAT 套接字，切换角色时关闭旧 TCP 中继流，避免续读旧角色的半帧。

入场时的通知合并、接收 HP 时的同步标记以及中继和窗口焦点边界见[会话审阅记录](character-session-review.md)。

原 `51F090/51CC50` 按对象类型和 UID 登记、查找。`4DF48B..4DF4A2` 给活动角色安装类型 `0x111`；`42CA98` 以相同类型和频道角色 UID 查找。生产活动对象沿用这一完整身份。NUDP `sender` 字节另取成员座位 0..7，不截取账号或 UID。城镇 `CNRDVirtualCharacter` 的运动对象具有不同类型，未将其运动强行替换为战斗角色运动。

## NUDPCore、UDP、中继及 NAT

`crates/protocol/src/nudp.rs` 保存公共编码和可靠状态机；`peer_network.rs` 拥有实际 UDP、TCP 中继、NAT 探测及成员生命周期；正式网络线程直接使用这些生产模块，未建立测试专用业务实现。

| 链路 | 同版本原地址及确认的行为 |
| --- | --- |
| 游戏正文 | `93FD00 → B3C7F0/B3E3F0`；七字节头为 kind、opcode、正文校验。多项式来自 `CFD550/CFD570`，为 `0x4DB89129`，不能替换为标准 zlib CRC。 |
| 正文变换 | `CFB8F0` 初始化保护的零种子；`92B770/92B830` 得到低 16 位 `0x7304`；`942550 → 92B510` 先解码再校验。与频道正文变换分离。 |
| 数据块 | `BE1E70/BE2280`：kind、u32 sequence、u16 length、u8 sender、u8 tag，共九字节头。可靠应用消息另带 u16 长度，非可靠消息不带。 |
| 可靠接收及确认 | `BE2980 → BE4C10` 按序交付、乱序缓存、重复不交付；`BE55D0/BE5530` 累计确认及最高位优先位图；生成跨度封顶 245。 |
| 超时及聚合 | `BDF010/BE24D0/BE59A0`：严格超过 60ms 提交聚合；可靠重发条件为无符号 `sent + 600 < now`，包含原回绕行为。新可靠包可捎带旧包，可靠包可捎带 ACK。 |
| MTU 消费 | `93E7B0` ICMP 探测；`9415A1 → BDEE70` 取双方 MTU 较小值；`BDF510` 再封顶 1024。原入队大小比较不包含新消息的两字节前缀。 |
| 路由检查 | `9401D0/942550` 的 opcode0 正文包含自身座位、检查阶段及地址类型；内网、外网、中继分别为 0/1/2，初选后优先较小地址类型。 |
| TCP 中继 | `BDF9B0` 注册账号；`BDFDA0` 发送十二字节头 `{kind:u16,total:u16,source:u32,target:u32}`；服务端将 kind1 改为3；`BE2CD0` 剥离中继头再进入同一块接收器。 |
| NAT | `93EC90/93EE80` 同一 UDP 套接字执行两端口和交叉端口检查，500ms 重试；原类型 1/2/3/4；登记后每 10 秒发送原零字节保持映射。 |

CHANNELINFO 提供 NAT 主机列表和两个独立端口，LOGIN_OK 提供账号及中继地址；端点不从频道端口猜测。SET_IP 仍使用原频道命令、AES 和序号。原 `GET_USERINFO` 命令编号是 8，SET_IP 是 2；修正了项目此前将主动角色列表请求也写成 2 的冲突，USERINFO 通知编号仍为 2。

Rust 服务端提供真实双端口 NAT 和 TCP 中继。中继授权随认证频道租约生效，注册前/后空闲 5/30 秒释放，输出队列容量为 51199。TCP 半帧、粘包和短写分别保存。断开后按原五秒窗口重建传输连接，保留 NUDP 序号及待确认消息；空闲接收端也会主动重连。中继只转发原字节，不计算 HP/MP。另增加“数据 source 必须等于注册账号”校验，这是项目服务端的额外约束，不声称参考服务端本身已有这项检查。

## 证据和验证

唯一原 EXE SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。

- [指令和来源摘要](evidence/character-session-nudp-exe.json)、[完整指令正文](evidence/character-session-nudp-exe.txt)、[REA 原记录](evidence/character-session-nudp-rea.json)。REA 只筛选记录及保留现有依赖，不改写反编译正文；导出未提供的上游链接明确列出。
- 本地 `references/Citris60-Server` 的 ChannelCodec、PeerAddress、PeerRelayServer、NatProbeServer、PacketIds、RequestPackets、AccountHandlers、PeerNetworkHandlers、PartyRegistry；具体字节摘要保存在证据中。参考代码中的部分 CB 地址属于其它布局，未套用到当前 EXE。
- HP/MP 赋值、延迟通知、恢复小数及成长复用[公共属性](character-common-attributes.md)、[HP](character-attributes-hp.md)及[自动恢复](character-regeneration.md)已核实的公共链，不在 UI 或中继重写公式。

执行：

```powershell
.venv\Scripts\python.exe tools/verify_character_session.py
```

输出位于 `artifacts/character-session/verification.json`，含阶段日志、实际源码和二进制 SHA-256、验证期间源码漂移检查。独立构建目录为 `target/session-nudp`，测试只创建随机端口、临时数据库和自己拥有的进程，不停止用户服务、不操作桌面。

原机器码比较包括 64 组游戏消息、18 组数据块、30 组 ACK、7 组重发时钟、24 组 MTU 聚合边界及两种 ACK 捎带组合。外部系统发送、容器查询等夹具边界在 `tests/reference_nudp_exe.py` 明示，不能将其表述为完整原客户端联机执行。

实际套接字覆盖 UDP 直达、强制 TCP 中继、空闲超过 30 秒后重连、可靠确认清空、完整 HP/MP 消费以及重装相同详情不治疗。正式 `CharacterFlow` 测试另通过透明测试代理送出后续等级和详情通知，分段 TCP 正文；独立对端执行原机器码编码 HP/MP，经真实中继更新正式 HUD/个人信息，检查重复开窗不重置数值且不回送收到的 HP/MP。代理只提供隔离测试的拓扑和通知，未修改客户端检查点值。

## 范围边界

传输层支持八个网络座位；当前生产适配消费 PARTY_INFO 四人组队座位和 PARTY_IPINFO，IPINFO 先到也会缓存，资料重复通知不重置可靠序号。PVP 场景所有者可使用公共八座位接口，但本轮没有新增 PVP 房间协议、完整组队业务、远端活动对象生成、副本生命周期或技能/受击结算。当前私人城镇没有其他战斗成员，接通底层传输并不会自行创建组队。

常驻装备数值见[默认装备、强化和增幅](../pvf-script/equipment-stats.md)。本页验收未覆盖异常状态容器、背包负重实际消费者和条件附加效果。非 100 体力仍沿用既有明确拒绝边界。NAT 多主机按声明顺序尝试，未复现原随机选取策略；非 Windows 使用原 DLL 不可用分支的 740 回退，未做该平台运行验收。超出聚合上限的可靠应用消息明确报错，未复刻原重复刷空循环，也未发明缺乏证据的应用层分片机制。原客户端真实联网、多机器 NAT、公网丢包和所有 PVP 场景规则未由本轮本地验证证明。

运行时须同时使用本轮新客户端与新服务端；只启动新客户端无法更新已监听的旧服务端及其旧握手/命令编号。
