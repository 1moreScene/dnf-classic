import { StrictMode, useCallback, useEffect, useId, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { createRoot } from 'react-dom/client';
import { api, picture } from './api';
import type { Account, Action, Character, Item, Page } from './api';
import './style.css';
import './connection.css';

/** 延迟筛选仅影响查询频率，翻页及账号切换始终读取新快照。 */
function useSearch(value: string): string {
  const [search, setSearch] = useState(value);
  useEffect(() => { const timer = setTimeout(() => setSearch(value), 200); return () => clearTimeout(timer); }, [value]);
  return search;
}

/** 取消过时的查询，避免较慢的旧响应覆盖已选择账号或搜索条件。 */
function usePage<T>(path: string, body: unknown, revision: number, enabled: boolean, connectionVersion: number | undefined, onError: (error: unknown) => void) {
  const [data, setData] = useState<Page<T>>({ rows: [], total: 0, page: 0, page_size: 50 });
  const [dataVersion, setDataVersion] = useState<number | undefined>();
  const [loading, setLoading] = useState(false);
  const query = JSON.stringify(body);
  useEffect(() => {
    if (!enabled) {
      setData({ rows: [], total: 0, page: 0, page_size: 50 }); setLoading(false);
      setDataVersion(connectionVersion);
      return;
    }
    const controller = new AbortController();
    setLoading(true);
    void api<Page<T>>(path, JSON.parse(query), controller.signal).then(value => {
      if (!controller.signal.aborted) { setData(value); setDataVersion(connectionVersion); }
    }).catch((e: Error) => {
      if (!controller.signal.aborted) { onError(e); setData(previous => ({ ...previous, rows: [], total: 0, page: 0 })); setDataVersion(connectionVersion); }
    }).finally(() => { if (!controller.signal.aborted) setLoading(false); });
    return () => controller.abort();
  }, [path, query, revision, enabled, connectionVersion, onError]);
  // 服务变更的这一帧立即隐藏旧表，不能等新查询返回后才撤下旧角色按钮。
  const current = dataVersion === connectionVersion;
  return { data: current ? data : { rows: [], total: 0, page: 0, page_size: 50 }, loading: loading || !current };
}

type ToastMessage = { id: number; text: string; error: boolean };

/** 每次操作独立计时五秒，新消息替换旧消息时重新计时，卸载时回收定时器。 */
function useToast() {
  const [toast, setToast] = useState<ToastMessage | null>(null);
  const sequence = useRef(0);
  const notify = useCallback((text: string, error = false) => {
    setToast({ id: ++sequence.current, text, error });
  }, []);
  const fail = useCallback((error: unknown) => {
    notify(error instanceof Error ? error.message : String(error), true);
  }, [notify]);
  const dismiss = useCallback(() => setToast(null), []);
  useEffect(() => {
    if (!toast) return;
    const timer = setTimeout(() => setToast(current => current?.id === toast.id ? null : current), 5000);
    return () => clearTimeout(timer);
  }, [toast]);
  return { toast, notify, fail, dismiss };
}

/** 连接和发放共用弹窗焦点、Esc、遮罩及滚动锁定，提交过程中禁止关闭。 */
function Dialog({ title, children, onClose }: { title: string; children: ReactNode; onClose?: () => void }) {
  const panel = useRef<HTMLDivElement>(null);
  const titleId = useId();
  useEffect(() => {
    const previousFocus = document.activeElement as HTMLElement | null;
    const previousOverflow = document.body.style.overflow;
    document.body.style.overflow = 'hidden';
    (panel.current?.querySelector<HTMLElement>('input:not(:disabled), select:not(:disabled)') ?? panel.current?.querySelector<HTMLElement>('button:not(:disabled)') ?? panel.current)?.focus();
    return () => { document.body.style.overflow = previousOverflow; previousFocus?.focus(); };
  }, []);
  return <div className="dialog-mask" onClick={event => { if (event.target === event.currentTarget) onClose?.(); }}>
    <div ref={panel} className="dialog-panel" role="dialog" aria-modal="true" aria-labelledby={titleId} tabIndex={-1}
      onKeyDown={event => {
        if (event.key === 'Escape') { event.preventDefault(); onClose?.(); }
        if (event.key !== 'Tab') return;
        const controls = panel.current?.querySelectorAll<HTMLElement>('input:not(:disabled), select:not(:disabled), button:not(:disabled), [tabindex="0"]');
        if (!controls?.length) { event.preventDefault(); panel.current?.focus(); return; }
        const first = controls[0], last = controls[controls.length - 1];
        if (event.shiftKey && (document.activeElement === first || document.activeElement === panel.current)) { event.preventDefault(); last.focus(); }
        else if (!event.shiftKey && (document.activeElement === last || document.activeElement === panel.current)) { event.preventDefault(); first.focus(); }
      }}>
      <h2 id={titleId}>{title}</h2>{children}
    </div>
  </div>;
}

/** 分页按钮使用服务端返回的总量与页大小，不假定当前页一定有下一页。 */
function Pager({ data, page, onChange }: { data: Page<unknown>; page: number; onChange: (page: number) => void }) {
  const pages = Math.max(1, Math.ceil(data.total / data.page_size));
  return <div className="pager"><span>{data.total.toLocaleString()} / {page + 1} · {pages}</span>
    <button aria-label="上一页" disabled={page === 0} onClick={() => onChange(page - 1)}>‹</button>
    <button aria-label="下一页" disabled={page + 1 >= pages} onClick={() => onChange(page + 1)}>›</button></div>;
}

/** 图标请求绑定物品编号，离页时取消请求并释放对象地址。 */
function ItemIcon({ id, onHover, onLeave }: { id: number; onHover: (element: HTMLButtonElement) => void; onLeave: () => void }) {
  const [source, setSource] = useState('');
  useEffect(() => {
    const controller = new AbortController(); let current = '';
    setSource('');
    void picture('icon', { id }, controller.signal).then(url => {
      if (controller.signal.aborted) { URL.revokeObjectURL(url); return; }
      current = url; setSource(url);
    }).catch(() => { /* 原素材中没有图标时保持空格，物品名称与详情仍可访问。 */ });
    return () => { controller.abort(); if (current) URL.revokeObjectURL(current); };
  }, [id]);
  return <button className="item-icon" aria-label={`物品 ${id}`} onMouseEnter={e => onHover(e.currentTarget)}
    onMouseLeave={onLeave} onFocus={e => onHover(e.currentTarget)} onBlur={onLeave}>
    {source && <img src={source} alt="" />}</button>;
}

type Hover = { item: Item; x: number; y: number };

/** 悬停图来自 Rust 的原说明窗绘制，F6 详情开关不在 TypeScript 中重新解释脚本。 */
function ItemInfo({ hover, character, seed, selection, onError }: {
  hover: Hover; character: number | null; seed: number; selection: number; onError: (error: string) => void;
}) {
  const [detailed, setDetailed] = useState(false);
  const [source, setSource] = useState('');
  const image = useRef<HTMLImageElement>(null);
  const [position, setPosition] = useState({ left: hover.x, top: hover.y });
  useEffect(() => {
    /** 按住 F6 时只处理首次按下，沿用客户端切换语义。 */
    function key(event: KeyboardEvent) {
      if (event.key === 'F6' && !event.repeat) { event.preventDefault(); setDetailed(value => !value); }
    }
    window.addEventListener('keydown', key); return () => window.removeEventListener('keydown', key);
  }, []);
  useEffect(() => {
    const controller = new AbortController(); let current = '';
    setSource('');
    const timer = setTimeout(() => {
      void picture('item-info', { id: hover.item.id, character_id: character, detailed, seed, selection }, controller.signal).then(url => {
        if (controller.signal.aborted) { URL.revokeObjectURL(url); return; }
        current = url; setSource(url);
      }).catch((error: Error) => { if (!controller.signal.aborted) onError(error.message); });
    }, 120);
    return () => { clearTimeout(timer); controller.abort(); if (current) URL.revokeObjectURL(current); };
  }, [hover.item.id, character, detailed, seed, selection, onError]);
  /** 只调整说明窗在浏览器中的位置，图像保持原始整数像素。 */
  function place() {
    if (image.current) setPosition({
      left: Math.max(8, Math.min(hover.x, window.innerWidth - image.current.naturalWidth - 12)),
      top: Math.max(8, Math.min(hover.y, window.innerHeight - image.current.naturalHeight - 12)),
    });
  }
  return source ? <div className="item-info" role="tooltip" style={position}>
    <img ref={image} src={source} alt={hover.item.name} onLoad={place} /></div> : null;
}

/** 正整数统一校验，拒绝空值、小数、负数和超出协议字段宽度的输入。 */
function integer(value: string, minimum: number, maximum: number): number {
  if (!/^\d+$/.test(value)) throw new Error('数值无效');
  const result = Number(value);
  if (!Number.isSafeInteger(result) || result < minimum || result > maximum) throw new Error('数值超出范围');
  return result;
}

/** 账号、角色及物品表共用选中角色；发放期间锁住选择，响应后刷新实际数据库快照。 */
function App() {
  const { toast, notify, fail, dismiss } = useToast();
  const [revision, setRevision] = useState(0);
  const [connected, setConnected] = useState(false);
  const [connectionVersion, setConnectionVersion] = useState<number | undefined>();
  const [connectionOpen, setConnectionOpen] = useState(false);
  const [apiUrl, setApiUrl] = useState('');
  const [connecting, setConnecting] = useState(false);
  const activeConnectionVersion = useRef<number | undefined>(undefined);
  const [accountId, setAccountId] = useState<number | null>(null);
  const [characterId, setCharacterId] = useState<number | null>(null);
  const [selected, setSelected] = useState<Character | null>(null);
  const [accountQuery, setAccountQuery] = useState(''); const aq = useSearch(accountQuery);
  const [characterQuery, setCharacterQuery] = useState(''); const cq = useSearch(characterQuery);
  const [itemQuery, setItemQuery] = useState(''); const iq = useSearch(itemQuery);
  const [itemKind, setItemKind] = useState('');
  const [accountPage, setAccountPage] = useState(0); const [characterPage, setCharacterPage] = useState(0); const [itemPage, setItemPage] = useState(0);
  const accounts = usePage<Account>('accounts', { q: aq, page: accountPage }, revision, connected, connectionVersion, fail);
  const characters = usePage<Character>('characters', { q: cq, page: characterPage, account_id: accountId }, revision, connected, connectionVersion, fail);
  const items = usePage<Item>('items', { q: iq, page: itemPage, kind: itemKind }, revision, connected, connectionVersion, fail);
  const [item, setItem] = useState<Item | null>(null);
  const [experience, setExperience] = useState(''); const [sp, setSp] = useState(''); const [level, setLevel] = useState('');
  const [quantity, setQuantity] = useState('1'); const [seed, setSeed] = useState('0'); const [selection, setSelection] = useState('0');
  const [hover, setHover] = useState<Hover | null>(null);
  const [busy, setBusy] = useState(false);
  const grantPending = useRef(false);
  const [levelLimit, setLevelLimit] = useState<number | undefined>();
  useEffect(() => {
    const controller = new AbortController();
    let timer: ReturnType<typeof setTimeout> | undefined;
    let initialized = false;
    let wasConnected = false;
    let lastError = '';
    /** 自动等待服务启动和重新发现重启后的服务，变更目标后清空旧角色选择。 */
    async function status() {
      try {
        const value = await api<{ level_limit?: number; connected: boolean; auto_connect?: boolean; connection_version?: number }>('status', {}, controller.signal);
        if (controller.signal.aborted) return;
        lastError = '';
        setLevelLimit(value.level_limit); setConnected(value.connected);
        setConnectionVersion(value.connection_version);
        if (!initialized) setConnectionOpen(!value.connected && !value.auto_connect);
        if (value.connected && value.connection_version !== activeConnectionVersion.current || !value.connected && wasConnected) {
          setAccountId(null); setCharacterId(null); setSelected(null); setItem(null); setHover(null);
          setAccountPage(0); setCharacterPage(0); setItemPage(0); setRevision(previous => previous + 1);
          if (value.connected) setConnectionOpen(false);
        }
        initialized = true; wasConnected = value.connected; activeConnectionVersion.current = value.connection_version;
      } catch (caught) {
        if (!controller.signal.aborted) {
          const text = caught instanceof Error ? caught.message : String(caught);
          if (text !== lastError) fail(caught);
          lastError = text;
        }
      } finally {
        if (!controller.signal.aborted) timer = setTimeout(() => { void status(); }, 1000);
      }
    }
    void status();
    return () => { controller.abort(); if (timer) clearTimeout(timer); };
  }, [fail]);
  useEffect(() => { setAccountPage(0); }, [aq]);
  useEffect(() => { setCharacterPage(0); }, [cq, accountId]);
  useEffect(() => { setItemPage(0); setHover(null); }, [iq, itemKind]);
  useEffect(() => {
    const found = characters.data.rows.find(row => row.id === characterId);
    if (found) setSelected(found);
  }, [characters.data, characterId]);

  /** 连接成功后清空上一服务的角色和物品目标，令牌仅交给当前工具进程。 */
  async function connect() {
    setConnecting(true);
    try {
      const state = await api<{ connected: boolean; level_limit: number; connection_version: number }>('connect', { url: apiUrl });
      activeConnectionVersion.current = state.connection_version;
      setConnectionVersion(state.connection_version);
      setConnected(state.connected); setLevelLimit(state.level_limit); setConnectionOpen(false); setApiUrl('');
      setAccountId(null); setCharacterId(null); setSelected(null); setItem(null); setHover(null);
      setAccountPage(0); setCharacterPage(0); setItemPage(0); setRevision(value => value + 1);
      notify('已连接');
    } catch (caught) { fail(caught); }
    finally { setConnecting(false); }
  }

  /** 发放只提交一次，失败时显示服务端实际原因并重新读取结果，不自动重放。 */
  async function grant(makeAction: () => Action): Promise<boolean> {
    if (grantPending.current || !connected || !selected || characterId !== selected.id) return false;
    grantPending.current = true;
    try {
      const action = makeAction(); setBusy(true); setHover(null);
      await api('award', { character_id: selected.id, action }, undefined, connectionVersion);
      notify('已完成');
      return true;
    } catch (caught) { fail(caught); return false; }
    finally { grantPending.current = false; setBusy(false); setRevision(value => value + 1); }
  }

  /** 切换账号后清除角色目标，避免把上一账号的角色留在发放面板。 */
  function selectAccount(id: number | null) {
    setAccountId(id); setCharacterId(null); setSelected(null); setHover(null); setItem(null);
  }

  /** 选择物品会重置实例选项，不把装扮选择下标误用于另一件物品。 */
  function selectItem(row: Item) { setItem(row); setSelection('0'); setSeed('0'); setQuantity('1'); setHover(null); }

  /** 关闭发放弹窗时同步撤下实例预览，避免残留在表格上方。 */
  function closeItem() { setItem(null); setHover(null); }

  /** 表格与发放弹窗共用物品预览位置和消费者。 */
  function showItemInfo(row: Item, element: HTMLButtonElement) {
    const rect = element.getBoundingClientRect();
    setHover({ item: row, x: rect.right + 12, y: rect.top });
  }

  /** 只有发放成功才关闭设置，参数或服务端错误保留当前输入供修正。 */
  async function sendItem() {
    if (!item) return;
    if (await grant(() => ({ kind: 'item', id: item.id, amount: integer(quantity, 1, 0xffffffff), seed: integer(seed, 0, 0xffffffff), selection: integer(selection, 0, Math.max(0, item.selections - 1)) }))) closeItem();
  }

  return <div className="app">
    <header className="topbar" inert={connectionOpen || !!item}><div className="brand"><span className="brand-mark">GM</span><h1>GM Tool</h1><span className="brand-version">DNF 60</span></div>
      <div className="header-actions"><button disabled={busy || connecting} onClick={() => setConnectionOpen(true)}>连接</button>
      <button className="refresh" disabled={busy || !connected} onClick={() => { setRevision(value => value + 1); setHover(null); }}>刷新 <span>↻</span></button></div></header>
    <main inert={connectionOpen || !!item}>
      <aside className="panel accounts"><div className="section-title"><h2>账号</h2><span>{accounts.data.total.toLocaleString()}</span></div>
        <input aria-label="搜索账号" type="search" placeholder="搜索" value={accountQuery} onChange={e => setAccountQuery(e.target.value)} />
        <button className={`account all ${accountId === null ? 'active' : ''}`} disabled={busy} onClick={() => selectAccount(null)}>所有账号 <span>↗</span></button>
        <div className="account-list" aria-busy={accounts.loading}>
          {accounts.data.rows.map(row => <button key={row.id} className={`account ${accountId === row.id ? 'active' : ''}`} disabled={busy}
            onClick={() => selectAccount(row.id)}><span className="account-avatar">{row.name.slice(0, 1)}</span><span className="account-name">{row.name}<small>#{row.id}</small></span><span className="count">{row.characters}</span></button>)}
        </div><Pager data={accounts.data} page={accountPage} onChange={setAccountPage} />
      </aside>
      <section className="workspace">
        <section className="panel characters"><div className="section-title"><h2>角色</h2><span>{characters.data.total.toLocaleString()}</span>
          <input aria-label="搜索角色" type="search" placeholder="搜索" value={characterQuery} onChange={e => setCharacterQuery(e.target.value)} /></div>
          <div className="table-scroll"><table aria-label="角色" aria-busy={characters.loading}><thead><tr><th>角色</th><th>账号</th><th>Lv</th><th>经验值</th><th>SP</th><th>状态</th></tr></thead>
            <tbody>{characters.data.rows.map(row => <tr key={row.id} className={characterId === row.id ? 'selected' : ''}>
              <td><button className="character-select" disabled={busy} onClick={() => { setCharacterId(row.id); setSelected(row); setHover(null); }}>
                <span className="selection-dot" />{row.name}<small>#{row.id}</small></button></td>
              <td>{row.account}</td><td className="numeric">{row.level}</td><td className="numeric">{row.experience.toLocaleString()}</td><td className="numeric">{row.skill_points.toLocaleString()}</td>
              <td><span className={`status ${row.online ? 'online' : ''}`}>{row.online ? '在线' : '离线'}</span></td></tr>)}</tbody></table></div>
          <Pager data={characters.data} page={characterPage} onChange={setCharacterPage} />
        </section>
        <section className="panel grants"><div className="section-title"><h2>{selected?.name ?? '角色'}</h2>{selected && <span>Lv {selected.level}</span>}</div>
          <fieldset disabled={busy || !selected}><form onSubmit={e => { e.preventDefault(); void grant(() => ({ kind: 'experience', amount: integer(experience, 1, 0xffffffff) })); }}>
            <label htmlFor="experience">经验值</label><div className="input-action"><input id="experience" inputMode="numeric" value={experience} onChange={e => setExperience(e.target.value)} /><button type="submit">发送</button></div></form>
          <form onSubmit={e => { e.preventDefault(); void grant(() => ({ kind: 'skill_points', amount: integer(sp, 1, 0xffff) })); }}>
            <label htmlFor="sp">SP</label><div className="input-action"><input id="sp" inputMode="numeric" value={sp} onChange={e => setSp(e.target.value)} /><button type="submit">发送</button></div></form>
          <form onSubmit={e => { e.preventDefault(); void grant(() => ({ kind: 'level', level: integer(level, (selected?.level ?? 0) + 1, levelLimit ?? 0) })); }}>
            <label htmlFor="level">Lv</label><div className="input-action"><input id="level" inputMode="numeric" value={level} onChange={e => setLevel(e.target.value)} /><button type="submit" disabled={!levelLimit}>提升</button></div></form></fieldset>
        </section>
        <section className="panel items"><div className="section-title"><h2>物品</h2><span>{items.data.total.toLocaleString()}</span>
          <div className="item-filters"><select aria-label="物品类型" value={itemKind} onChange={e => setItemKind(e.target.value)}>
            <option value="">全部类型</option>{items.data.kinds?.filter(Boolean).map(kind => <option key={kind} value={kind}>{kind}</option>)}
          </select><input aria-label="搜索物品" type="search" placeholder="搜索" value={itemQuery} onChange={e => setItemQuery(e.target.value)} /></div></div>
          <div className="table-scroll item-table"><table aria-label="物品" aria-busy={items.loading}><thead><tr><th>图标</th><th>编号</th><th>名称</th><th>类型</th><th>Lv</th><th /></tr></thead>
            <tbody>{items.data.rows.map(row => <tr key={row.id} className={item?.id === row.id ? 'selected' : ''}>
              <td><ItemIcon id={row.id} onHover={element => showItemInfo(row, element)} onLeave={() => setHover(null)} /></td>
              <td className="numeric item-id">{row.id}</td><td className={`rarity rarity-${row.rarity ?? 0}`}>{row.name || row.id}</td><td className="item-kind">{row.kind}</td><td className="numeric">{row.level ?? '—'}</td>
              <td><button className="send-item" disabled={busy || !selected || !connected || !row.grantable} aria-label={`发送物品 ${row.id}`} onClick={() => selectItem(row)}>发送</button></td></tr>)}</tbody></table></div>
          <Pager data={items.data} page={itemPage} onChange={setItemPage} />
        </section>
      </section>
    </main>
    {toast && <div key={toast.id} className={`toast ${toast.error ? 'error' : ''}`} role={toast.error ? 'alert' : 'status'}>
      <span>{toast.text}</span><button aria-label="关闭消息" onClick={dismiss}>×</button></div>}
    {hover && <ItemInfo key={hover.item.id} hover={hover} character={characterId} seed={hover.item.id === item?.id ? Number(seed) || 0 : 0} selection={hover.item.id === item?.id ? Number(selection) || 0 : 0} onError={fail} />}
    {item && <Dialog title="发送物品" onClose={busy ? undefined : closeItem}>
      <form className="item-grant" onSubmit={event => { event.preventDefault(); void sendItem(); }}>
        <div className="grant-target"><span>{selected?.name}</span><small>#{selected?.id}</small></div>
        <div className="chosen-item"><ItemIcon id={item.id} onHover={element => showItemInfo(item, element)} onLeave={() => setHover(null)} />
          <div>{item.name || item.id}<small>#{item.id}</small></div></div>
        <fieldset disabled={busy}><label>数量<input aria-label="物品数量" inputMode="numeric" value={quantity} onChange={event => setQuantity(event.target.value)} /></label>
          <label>品质<input aria-label="物品品质" inputMode="numeric" value={seed} disabled={!item.kind.includes('weapon') && !['[title name]', '[coat]', '[shoulder]', '[pants]', '[shoes]', '[waist]', '[amulet]', '[wrist]', '[ring]'].includes(item.kind)} onChange={event => setSeed(event.target.value)} /></label>
          {!!item.selections && <label>选择属性<select aria-label="选择属性" value={selection} onChange={event => setSelection(event.target.value)}>{Array.from({ length: item.selections }, (_, index) => <option key={index} value={index}>{index}</option>)}</select></label>}
        </fieldset><div className="dialog-actions"><button type="button" disabled={busy} onClick={closeItem}>取消</button>
          <button className="primary" disabled={busy || !selected || !item.grantable || !connected} type="submit">发送到背包</button></div>
      </form>
    </Dialog>}
    {connectionOpen && <Dialog title="连接管理 API" onClose={connecting ? undefined : () => { setConnectionOpen(false); setApiUrl(''); }}>
      <form className="connection-panel" onSubmit={event => { event.preventDefault(); void connect(); }}>
        <label htmlFor="api-url">管理 API</label>
        <input id="api-url" type="password" autoComplete="off" value={apiUrl} disabled={connecting} onChange={event => setApiUrl(event.target.value)} />
        <div className="dialog-actions"><button type="button" disabled={connecting} onClick={() => { setConnectionOpen(false); setApiUrl(''); }}>取消</button>
          <button className="primary" type="submit" disabled={connecting || !apiUrl}>连接</button></div>
      </form>
    </Dialog>}
  </div>;
}

createRoot(document.getElementById('root')!).render(<StrictMode><App /></StrictMode>);
