import {clearAuthToken} from '../../../utils/authSession';
import {readCsrfToken} from '../../../utils/csrf';
import {
    DAILY_BAIT_REFRESH,
    MAX_BAIT_CAP,
    type CatchId,
    type CatchOutcome,
    type Direction,
    type FishId,
    type FishingStateData,
    type RollableCatchId,
    isCatchId,
    isFishId,
} from './catalog';

export interface ServerFishingStatsDto {
    inventory_total: number;
    stolen_total: number;
    lifetime_stolen: number;
    crab_pinches: number;
    trash_total: number;
    inventory_counts: Record<string, number>;
    stolen_counts: Record<string, number>;
    discovered_ids: string[];
    last_catch_id?: string | null;
    daily_catches?: number;
    daily_limit?: number;
    bait_count?: number;
    bait_cap?: number;
}

export interface CastChallenge {
    castId: string;
    waitMs: number;
    sequence: Direction[];
    qteWindowMs: number;
    baitCount: number;
    baitCap: number;
}

export interface ServerReelResult {
    catchId: RollableCatchId;
    outcome: CatchOutcome;
    recoveredIds: FishId[];
    stats: FishingStateData;
}

export type LeaderboardSort = 'inventory' | 'stolen' | 'crab';

export interface LeaderboardEntry {
    rank: number;
    user_id: number;
    nickname: string;
    avatar?: string | null;
    inventory_total: number;
    stolen_total: number;
    lifetime_stolen: number;
    crab_pinches: number;
    discovered_count: number;
}

interface ApiEnvelope<T> {
    data?: T;
    error?: {code?: string; message?: string};
}

export function getAuthToken(): string | null {
    try {
        const token = localStorage.getItem('tokenKey')?.trim() ?? '';
        return token.length > 0 ? token : null;
    } catch {
        return null;
    }
}

export function mapServerStats(dto: ServerFishingStatsDto): FishingStateData {
    const inventoryCounts: Partial<Record<FishId, number>> = {};
    const stolenCounts: Partial<Record<FishId, number>> = {};
    for (const [k, v] of Object.entries(dto.inventory_counts ?? {})) {
        if (isFishId(k) && v > 0) inventoryCounts[k] = v;
    }
    for (const [k, v] of Object.entries(dto.stolen_counts ?? {})) {
        if (isFishId(k) && v > 0) stolenCounts[k] = v;
    }
    const discoveredIds: CatchId[] = [];
    for (const id of dto.discovered_ids ?? []) {
        if (isCatchId(id)) discoveredIds.push(id);
    }
    return {
        inventoryTotal: Math.max(0, dto.inventory_total ?? 0),
        stolenTotal: Math.max(0, dto.stolen_total ?? 0),
        lifetimeStolen: Math.max(0, dto.lifetime_stolen ?? 0),
        crabPinches: Math.max(0, dto.crab_pinches ?? 0),
        trashTotal: Math.max(0, dto.trash_total ?? 0),
        inventoryCounts,
        stolenCounts,
        discoveredIds,
        lastCatchId: dto.last_catch_id && isCatchId(dto.last_catch_id) ? dto.last_catch_id : undefined,
        dailyCatches: dto.daily_catches,
        dailyLimit: dto.daily_limit,
        baitCount: Math.max(0, dto.bait_count ?? DAILY_BAIT_REFRESH),
        baitCap: dto.bait_cap ?? MAX_BAIT_CAP,
    };
}

const FETCH_TIMEOUT_MS = 8000;

function makeNetworkError(message: string, cause: unknown): Error {
    return Object.assign(new Error(message), {cause});
}

async function fetchWithTimeout(input: string, init?: RequestInit, timeoutMs = FETCH_TIMEOUT_MS): Promise<Response> {
    const controller = new AbortController();
    const timer = window.setTimeout(() => controller.abort(), timeoutMs);
    try {
        return await fetch(input, {...init, signal: controller.signal});
    } catch (err) {
        if (err instanceof DOMException && err.name === 'AbortError') {
            throw makeNetworkError('网络响应超时，请稍后再抛一竿喵～', err);
        }
        throw makeNetworkError('网络有点波动，连接暂时中断啦，请再试一次喵～', err);
    } finally {
        window.clearTimeout(timer);
    }
}

async function parseEnvelope<T>(resp: Response): Promise<T> {
    let json: ApiEnvelope<T>;
    try {
        json = (await resp.json()) as ApiEnvelope<T>;
    } catch {
        throw new Error(resp.status >= 500 ? '服务器开小差了，稍后再试喵～' : `请求失败 (HTTP ${resp.status})`);
    }
    if (!resp.ok || json.data === undefined) {
        const err = new Error(json.error?.message || `HTTP ${resp.status}`) as Error & {code?: string};
        err.code = json.error?.code;
        throw err;
    }
    return json.data;
}

export async function fetchMyFishingStats(token: string): Promise<FishingStateData> {
    const resp = await fetchWithTimeout('/api/v1/me/fishing', {
        credentials: 'include',
        headers: {Authorization: `Bearer ${token}`},
        cache: 'no-store',
    });
    if (resp.status === 401) clearAuthToken(token);
    const dto = await parseEnvelope<ServerFishingStatsDto>(resp);
    return mapServerStats(dto);
}

export async function startServerCast(token: string): Promise<CastChallenge> {
    const csrf = readCsrfToken();
    const resp = await fetchWithTimeout('/api/v1/me/fishing/cast', {
        method: 'POST',
        credentials: 'include',
        headers: {
            Authorization: `Bearer ${token}`,
            ...(csrf ? {'X-CSRF-Token': csrf} : {}),
        },
    });
    if (resp.status === 401) clearAuthToken(token);
    const data = await parseEnvelope<{
        cast_id: string;
        wait_ms: number;
        sequence: Direction[];
        qte_window_ms: number;
        bait_count: number;
        bait_cap: number;
    }>(resp);
    return {
        castId: data.cast_id,
        waitMs: data.wait_ms,
        sequence: data.sequence,
        qteWindowMs: data.qte_window_ms,
        baitCount: data.bait_count,
        baitCap: data.bait_cap,
    };
}

export async function settleServerReel(
    token: string,
    castId: string,
    inputs: Direction[],
): Promise<ServerReelResult> {
    const csrf = readCsrfToken();
    const resp = await fetchWithTimeout('/api/v1/me/fishing/reel', {
        method: 'POST',
        credentials: 'include',
        headers: {
            Authorization: `Bearer ${token}`,
            'Content-Type': 'application/json',
            ...(csrf ? {'X-CSRF-Token': csrf} : {}),
        },
        body: JSON.stringify({cast_id: castId, inputs}),
    });
    if (resp.status === 401) clearAuthToken(token);
    const data = await parseEnvelope<{
        catch_id: string;
        outcome: CatchOutcome;
        recovered_ids: string[];
        stats: ServerFishingStatsDto;
    }>(resp);
    return {
        catchId: data.catch_id === 'empty' ? 'empty' : isCatchId(data.catch_id) ? data.catch_id : 'sardine',
        outcome: data.outcome,
        recoveredIds: (data.recovered_ids ?? []).filter(isFishId),
        stats: mapServerStats(data.stats),
    };
}

export async function fetchFishingLeaderboard(sort: LeaderboardSort): Promise<LeaderboardEntry[]> {
    const resp = await fetchWithTimeout(`/api/v1/public/fishing/leaderboard?sort=${encodeURIComponent(sort)}&limit=20`, {
        cache: 'no-store',
    });
    const data = await parseEnvelope<{sort: string; items: LeaderboardEntry[]}>(resp);
    return data.items ?? [];
}
