import type { TempUser } from './tempUsers.ts';
import { quotaChipText, quotaLevel, type QuotaLevel } from '../../../utils/quota.ts';

export const isFrozen = (u: TempUser): boolean => Number(u.status ?? 0) !== 0;

export const isMuted = (u: TempUser): boolean => !!u.muted;

export const MUTE_FOREVER = '9999-12-31 23:59:59';

export const muteUntilText = (v?: string | null): string => {
    if (!v) return '';
    if (v >= MUTE_FOREVER) return '永久';
    return v.slice(0, 16);
};

export const MUTE_DURATIONS: { hours: number; label: string }[] = [
    { hours: 1, label: '1 小时' },
    { hours: 24, label: '24 小时' },
    { hours: 24 * 7, label: '7 天' },
    { hours: 0, label: '永久' },
];

export const ACC_FILTERS: { key: string; label: string; match: (u: TempUser) => boolean }[] = [
    { key: 'all', label: '全部', match: () => true },
    { key: 'admin', label: '管理员账号', match: (u) => u.role === 'admin' },
    { key: 'user', label: '普通用户账号', match: (u) => u.role !== 'admin' },
    { key: 'frozen', label: '冻结账号', match: (u) => isFrozen(u) },
];

export const ASSIGNABLE_ROLES: { role: string; rank: number }[] = [
    { role: 'zako', rank: -2 },
    { role: 'user', rank: 0 },
    { role: 'admin', rank: 2 },
];

export const roleRank = (role?: string | null): number =>
    ASSIGNABLE_ROLES.find((r) => r.role === role)?.rank ?? -1;

export const ADMIN_ROLE_TIERS: string[] = ['user', 'zako'];

export const quotaChip = (u: TempUser): { text: string; level: QuotaLevel | null } => {
    const lim = u?.chatQuotaLimit;
    const used = u?.chatQuotaUsed;
    if (typeof lim !== 'number' || typeof used !== 'number') {
        return { text: '额度 —', level: null };
    }
    return { text: quotaChipText(used, lim), level: quotaLevel(lim - used, lim) };
};

export const NO_USERS: TempUser[] = [];
