export interface Page<T> { rows: T[]; total: number; page: number; page_size: number; kinds?: string[] }
export interface Account { id: number; name: string; characters: number }
export interface Character {
  id: number; account_id: number; account: string; name: string; job: number;
  growth: number; level: number; experience: number; skill_points: number; online: boolean;
}
export interface Item {
  id: number; name: string; path: string; kind: string; level: number | null;
  rarity: number | null; selections: number; grantable: boolean;
}
export type Action = { kind: 'experience' | 'skill_points'; amount: number }
  | { kind: 'level'; level: number }
  | { kind: 'item'; id: number; amount: number; seed: number; selection: number };

const tokenKey = `gm-tool:${location.host}`;
const fragment = new URLSearchParams(location.hash.slice(1));
if (fragment.has('token')) {
  sessionStorage.setItem(tokenKey, fragment.get('token') ?? '');
  history.replaceState(null, '', location.pathname);
}

/** 所有接口都向当前频道的同源 HTTP 服务提交，令牌不出现在查询串或图片地址中。 */
export async function request(path: string, body: unknown, signal?: AbortSignal, connectionVersion?: number): Promise<Response> {
  const headers: Record<string, string> = { 'Content-Type': 'application/json', 'X-GM-Token': sessionStorage.getItem(tokenKey) ?? '' };
  if (connectionVersion !== undefined) headers['X-GM-Connection-Version'] = String(connectionVersion);
  const response = await fetch(`/api/${path}`, {
    method: 'POST', headers,
    body: JSON.stringify(body), signal,
  });
  if (!response.ok) {
    const error = await response.json() as { error?: string };
    throw new Error(error.error ?? String(response.status));
  }
  return response;
}

/** 查询和发放共用错误处理；写操作不自动重试，避免重复发放。 */
export async function api<T>(path: string, body: unknown, signal?: AbortSignal, connectionVersion?: number): Promise<T> {
  return (await request(path, body, signal, connectionVersion)).json() as Promise<T>;
}

/** 图片保持原客户端像素，通过受认证的 POST 获取后生成仅限本页的临时地址。 */
export async function picture(path: string, body: unknown, signal?: AbortSignal): Promise<string> {
  return URL.createObjectURL(await (await request(path, body, signal)).blob());
}
