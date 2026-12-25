/**
 * Shared dynamic route loaders for Dashboard subpages.
 * Used both by React.lazy in router/index.tsx and by sidebar hover/focus prefetching
 * so switching tabs feels instantaneous without sacrificing code-splitting.
 */
export const loadDashboardHome = () => import('../pages/Dashboard/Home');
export const loadDashboardNotes = () => import('../pages/Dashboard/Notes');
export const loadDashboardAllNotes = () => import('../pages/Dashboard/Notes/AllNotes/index');
export const loadDashboardNewNotes = () => import('../pages/Dashboard/Notes/NewNotes/index');
export const loadDashboardAllCategorize = () => import('../pages/Dashboard/Notes/AllCategorize/index');
export const loadDashboardAllTag = () => import('../pages/Dashboard/Notes/AllTag/index');
export const loadDashboardTalks = () => import('../pages/Dashboard/Talks');
export const loadDashboardAlbums = () => import('../pages/Dashboard/Albums');
export const loadDashboardUsers = () => import('../pages/Dashboard/Users');
export const loadDashboardSupport = () => import('../pages/Support');
export const loadDashboardAnalytics = () => import('../pages/Dashboard/Analytics');
export const loadDashboardAnnouncement = () => import('../pages/Dashboard/Announcement');
export const loadDashboardUserControl = () => import('../pages/Dashboard/UserControl');

const PREFETCHERS: Record<string, Array<() => Promise<unknown>>> = {
    '': [loadDashboardHome],
    notes: [loadDashboardNotes, loadDashboardAllNotes],
    allnotes: [loadDashboardAllNotes],
    newnote: [loadDashboardNewNotes],
    allcategorize: [loadDashboardAllCategorize],
    alltags: [loadDashboardAllTag],
    comments: [loadDashboardTalks],
    albums: [loadDashboardAlbums],
    users: [loadDashboardUsers],
    support: [loadDashboardSupport],
    analytics: [loadDashboardAnalytics],
    announcement: [loadDashboardAnnouncement],
    usercontrol: [loadDashboardUserControl],
};

const prefetched = new Set<string>();

export function prefetchDashboardRoute(segment: string): void {
    const loaders = PREFETCHERS[segment];
    if (!loaders || prefetched.has(segment)) return;
    prefetched.add(segment);
    for (const load of loaders) {
        void load().catch(() => {
            prefetched.delete(segment);
        });
    }
}
