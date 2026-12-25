import embeddedSiteToursManifest from 'virtual:site-tours-manifest';
import getToken from '../../../apis/getToken';
import {isAdminToken} from '../../../utils/auth';

export type TourAudience = 'visitor' | 'user' | 'admin';
export type TourPlacement = 'top' | 'bottom' | 'left' | 'right' | 'center';

export interface TourStep {
    id: string;
    route?: string;
    target?: string;
    fallbackTarget?: string;
    /** Declarative shell reveal scopes required by this step (e.g. `["dashboard-sidebar", "waifu-tool"]`). */
    reveal?: string[];
    /** Reserved for future interactive tutorial steps that allow clicking through the spotlight cutout. */
    interactive?: boolean;
    title: string;
    enTitle?: string;
    body: string;
    enBody?: string;
    placement?: TourPlacement;
    actionLabel?: string;
    enActionLabel?: string;
    actionEvent?: string;
    beforeEnterEvent?: string;
    beforeEnterDetail?: Record<string, unknown>;
    afterLeaveEvent?: string;
}

export interface TourScript {
    id: string;
    kind?: 'tour' | 'task';
    version: string;
    audience: TourAudience[];
    badge: string;
    enBadge?: string;
    title: string;
    enTitle?: string;
    summary: string;
    enSummary?: string;
    steps: TourStep[];
}

export interface WhatsNewBanner {
    version: string;
    tourId: string;
    audience: TourAudience[];
    title: string;
    enTitle?: string;
    summary: string;
    enSummary?: string;
}

export interface TourManifest {
    manifestVersion: string;
    whatsNew?: WhatsNewBanner;
    tours: TourScript[];
}

export const TOUR_STORAGE_KEY = 'saudade_seen_tours_v1';
export const ACTIVE_TOUR_SESSION_KEY = 'saudade_active_tour_session_v1';

export interface ActiveTourSession {
    tourId: string;
    stepIdx: number;
    ts: number;
}

export function saveActiveTourSession(tourId: string, stepIdx: number): void {
    try {
        const payload: ActiveTourSession = {tourId, stepIdx, ts: Date.now()};
        sessionStorage.setItem(ACTIVE_TOUR_SESSION_KEY, JSON.stringify(payload));
    } catch {
        /* Ignore storage restrictions. */
    }
}

export function consumeActiveTourSession(): ActiveTourSession | null {
    try {
        const raw = sessionStorage.getItem(ACTIVE_TOUR_SESSION_KEY);
        if (!raw) return null;
        sessionStorage.removeItem(ACTIVE_TOUR_SESSION_KEY);
        const parsed = JSON.parse(raw) as Partial<ActiveTourSession>;
        if (
            typeof parsed.tourId === 'string' &&
            typeof parsed.stepIdx === 'number' &&
            typeof parsed.ts === 'number' &&
            Date.now() - parsed.ts < 6000
        ) {
            return {tourId: parsed.tourId, stepIdx: Math.max(0, Math.floor(parsed.stepIdx)), ts: parsed.ts};
        }
    } catch {
        /* Ignore malformed data. */
    }
    return null;
}

interface SeenTourStorage {
    seenVersions: string[];
    completedTours: string[];
    dismissedWelcome?: boolean;
}

/**
 * Single source of truth embedded directly from `frontend/public/site-tours.json` at build time.
 * Runtime still fetches `/site-tours.json` first so hot manifest edits work without rebuilding JS.
 */
export const FALLBACK_TOUR_MANIFEST: TourManifest = embeddedSiteToursManifest;

export function getCurrentTourAudience(): TourAudience {
    const token = getToken();
    if (!token) return 'visitor';
    return isAdminToken(token) ? 'admin' : 'user';
}

export function filterToursForAudience(manifest: TourManifest, audience: TourAudience): TourScript[] {
    return manifest.tours.filter(tour => tour.audience.includes(audience));
}

export function filterSwitcherToursForAudience(manifest: TourManifest, audience: TourAudience): TourScript[] {
    return manifest.tours.filter(tour => tour.audience.includes(audience) && tour.kind !== 'task');
}

export function resolveTourById(
    manifest: TourManifest,
    requestedId: string | undefined,
    audience: TourAudience,
    currentPath = typeof window !== 'undefined' ? window.location.pathname || '/' : '/',
): TourScript {
    const eligible = filterToursForAudience(manifest, audience);
    const pool = eligible.length > 0 ? eligible : manifest.tours;
    const key = (requestedId ?? '').trim().toLowerCase();

    if (!key || key === 'auto' || key === 'onboarding') {
        const onDashboard = currentPath.startsWith('/dashboard');
        const preferred =
            audience === 'admin' && onDashboard
                ? 'onboarding-admin'
                : audience === 'user' || audience === 'admin'
                  ? 'onboarding-user'
                  : 'onboarding-visitor';
        return pool.find(t => t.id === preferred) ?? pool[0];
    }

    const aliasMap: Record<string, string> = {
        visitor: 'onboarding-visitor',
        guest: 'onboarding-visitor',
        user: 'onboarding-user',
        member: 'onboarding-user',
        admin: 'onboarding-admin',
        dashboard: 'onboarding-admin',
        'whats-new': manifest.whatsNew?.tourId ?? 'whats-new-latest',
        whats_new: manifest.whatsNew?.tourId ?? 'whats-new-latest',
        new: manifest.whatsNew?.tourId ?? 'whats-new-latest',
        latest: manifest.whatsNew?.tourId ?? 'whats-new-latest',
        fishing: manifest.whatsNew?.tourId ?? 'whats-new-latest',
    };

    const resolvedId = aliasMap[key] ?? key;
    return pool.find(t => t.id === resolvedId) ?? pool[0];
}

export function readSeenTourStorage(): SeenTourStorage {
    try {
        const raw = localStorage.getItem(TOUR_STORAGE_KEY);
        if (!raw) return {seenVersions: [], completedTours: []};
        const parsed = JSON.parse(raw) as Partial<SeenTourStorage>;
        return {
            seenVersions: Array.isArray(parsed.seenVersions)
                ? parsed.seenVersions.filter((v): v is string => typeof v === 'string')
                : [],
            completedTours: Array.isArray(parsed.completedTours)
                ? parsed.completedTours.filter((v): v is string => typeof v === 'string')
                : [],
            dismissedWelcome: Boolean(parsed.dismissedWelcome),
        };
    } catch {
        return {seenVersions: [], completedTours: []};
    }
}

export function writeSeenTourStorage(next: SeenTourStorage): void {
    try {
        localStorage.setItem(TOUR_STORAGE_KEY, JSON.stringify(next));
    } catch {
        /* Storage can be unavailable in private browsing. */
    }
}

export function markTourVersionSeen(version: string): void {
    if (!version) return;
    const state = readSeenTourStorage();
    if (!state.seenVersions.includes(version)) {
        state.seenVersions.push(version);
    }
    state.dismissedWelcome = true;
    writeSeenTourStorage(state);
}

export function markTourCompleted(tourId: string, version?: string): void {
    const state = readSeenTourStorage();
    if (tourId && !state.completedTours.includes(tourId)) {
        state.completedTours.push(tourId);
    }
    if (version && !state.seenVersions.includes(version)) {
        state.seenVersions.push(version);
    }
    state.dismissedWelcome = true;
    writeSeenTourStorage(state);
}

let cachedManifest: TourManifest | null = null;
let inflightManifest: Promise<TourManifest> | null = null;

export async function loadTourManifest(force = false): Promise<TourManifest> {
    if (!force && cachedManifest) return cachedManifest;
    if (!force && inflightManifest) return inflightManifest;
    inflightManifest = (async () => {
        try {
            const resp = await fetch('/site-tours.json', {cache: 'no-cache'});
            if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
            const parsed = (await resp.json()) as Partial<TourManifest>;
            if (Array.isArray(parsed.tours) && parsed.tours.length > 0) {
                cachedManifest = {
                    manifestVersion: String(parsed.manifestVersion || FALLBACK_TOUR_MANIFEST.manifestVersion),
                    whatsNew: parsed.whatsNew ?? FALLBACK_TOUR_MANIFEST.whatsNew,
                    tours: parsed.tours,
                };
                return cachedManifest;
            }
        } catch {
            /* Graceful fallback to embedded manifest. */
        } finally {
            inflightManifest = null;
        }
        cachedManifest = FALLBACK_TOUR_MANIFEST;
        return FALLBACK_TOUR_MANIFEST;
    })();
    return inflightManifest;
}
