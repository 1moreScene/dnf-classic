# 管理 API 契约

GM Tool 通过 HTTP 连接服务端提供的管理接口。连接地址格式为 `http://主机:端口/#token=管理令牌`；HTTP 与 HTTPS 均可，地址不得包含账号、密码、额外路径或查询参数。地址中的令牌只交给本地工具进程，不作为查询参数转发。

所有管理请求使用 JSON POST，认证头为 `X-GM-Token`，`Origin` 为管理 API 自身的 origin。返回错误使用非 2xx 状态码及 `{"error":"原因"}`。工具不自动重试发放操作。

浏览器向本地工具提交 `/api/award` 时，另以 `X-GM-Connection-Version` 携带选中角色时的连接版本（由 `/api/status` 或 `/api/connect` 返回）。工具重连后拒绝缺失或过时的版本并返回 409，避免旧角色主键被发放给新服务中复用该编号的角色。此头只供工具校验，不转发给游戏管理 API。

默认从用户状态目录的 `gm-tool/management-api.json` 自动发现服务。Windows 的状态目录为 `%LOCALAPPDATA%`，其他系统为 `$XDG_STATE_HOME`，未设置时为 `~/.local/state`。环境变量 `GM_API_FILE` 可覆盖文件位置，空字符串关闭发现。服务启动器在 API 实际就绪后，以临时文件加原子替换发布：

```json
{ "gm_api": "http://127.0.0.1:实际端口/#token=管理令牌", "server_pid": 12345 }
```

工具每秒检查登记文件，通过 `/api/status` 验证后连接。服务重启可更换端口和令牌；工具重新握手并清除旧角色选择。启动器退出仅删除仍属于自己进程号的登记，旧进程不会删除替代进程的登记。登记文件包含管理凭据，应保留在当前用户的私有状态目录，不写入项目或前端文件。工具关闭不删除服务登记、不停止游戏进程。

`GM_API_URL` 或手动连接用于显式指定其他服务，成功后优先于本地发现。自动等待与重连仅执行连接和查询，不重放任何发放请求。

| 路径 | 请求 | 响应 |
| --- | --- | --- |
| `/api/status` | `{}` | `{ "level_limit": number }` |
| `/api/accounts` | `{ "q"?: string, "page"?: number }` | 账号分页 |
| `/api/characters` | `{ "q"?: string, "page"?: number, "account_id"?: number \| null }` | 角色分页 |
| `/api/items` | `{ "q"?: string, "page"?: number, "kind"?: string }` | 物品分页及完整类型列表 |
| `/api/award` | `{ "character_id": number, "action": Action }` | `{ "result": string }` |
| `/api/icon` | `{ "id": number }` | `image/png` |
| `/api/item-info` | `{ "id": number, "character_id"?: number \| null, "detailed"?: boolean, "seed"?: number, "selection"?: number }` | `image/png` |

分页格式为 `{ "rows": T[], "total": number, "page": number, "page_size": number }`。页码从零开始。

物品分页额外返回 `kinds: string[]`，从完整物品目录去重排序取得，不受当前搜索、类型或页码限制。`kind` 按原脚本类型值精确匹配，例如 `[weapon]`、`[material]`；省略或空字符串表示全部类型。类型与关键词共同过滤后再计算总数和分页，未知类型返回空结果。

账号字段：`id`、`name`、`characters`。角色字段：`id`、`account_id`、`account`、`name`、`job`、`growth`、`level`、`experience`、`skill_points`、`online`。物品字段：`id`、`name`、`path`、`kind`、`level`、`rarity`、`selections`、`grantable`。`grantable` 为 false 时界面禁用发放。详细 TypeScript 数据类型位于 `src/api.ts`。

Action 示例：

```json
{ "kind": "experience", "amount": 1000 }
```

其他 Action 为 `{ "kind": "skill_points", "amount": number }`、`{ "kind": "level", "level": number }`、`{ "kind": "item", "id": number, "amount": number, "seed": number, "selection": number }`。

`seed` 和 `selection` 的解释由管理服务负责。在线角色的租约、状态、事务、属性、经验/SP 结算及客户端通知均由管理服务处理。图标和说明窗通过管理 API 的 PNG 保留服务端提供的像素，前端不重新绘制说明内容。
