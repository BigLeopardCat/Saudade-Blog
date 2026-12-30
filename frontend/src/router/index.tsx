import { createBrowserRouter, Navigate, useParams, useSearchParams } from "react-router-dom";
import { lazy, Suspense, useEffect } from "react";
import { routePage } from "./RoutePage";
import { AuthRouter } from "../components/AuthRouter.tsx";
import NotFound from "../components/NotFound";
import { registerSpaNavigate } from "./spaNavigate.ts";
import {
    loadDashboardAlbums,
    loadDashboardAllCategorize,
    loadDashboardAllNotes,
    loadDashboardAllTag,
    loadDashboardAnalytics,
    loadDashboardAnnouncement,
    loadDashboardHome,
    loadDashboardNewNotes,
    loadDashboardNotes,
    loadDashboardSupport,
    loadDashboardTalks,
    loadDashboardUserControl,
    loadDashboardUsers,
} from "./dashboardPrefetch";

const Login = lazy(() => import("../pages/Login"));
// A cold 404 must not download the home layout and its media/widgets.
const App = lazy(() => import("../App.tsx"));
const ContentHome = lazy(() => import("../frontHome/Content/ContentHome"));
const Dashboard = lazy(() => import("../pages/Dashboard"));
const RiverBoard = lazy(() => import("../pages/RiverBoard/index"));
const Home = lazy(loadDashboardHome);
const Notes = lazy(loadDashboardNotes);
const Comments = lazy(loadDashboardTalks);
const Albums = lazy(loadDashboardAlbums);
const Users = lazy(loadDashboardUsers);
const Support = lazy(loadDashboardSupport);
const Analytics = lazy(loadDashboardAnalytics);
const UserControl = lazy(loadDashboardUserControl);
const AllNotes = lazy(loadDashboardAllNotes);
const NewNotes = lazy(loadDashboardNewNotes);
const AllCategorize = lazy(loadDashboardAllCategorize);
const AllTag = lazy(loadDashboardAllTag);
const AnnouncementManagement = lazy(loadDashboardAnnouncement);
const AboutMe = lazy(() => import("../frontHome/Content/AboutMe"));
const Categories = lazy(() => import("../frontHome/Content/Categories"));
const Talk = lazy(() => import("../frontHome/Content/Talk"));
const Times = lazy(() => import("../frontHome/Content/Times"));
const ReadArticle = lazy(() => import("../frontHome/Content/ReadArticle"));

// Reset editor state when its article coordinate changes.
const NewNotesRoute = () => {
    const { id } = useParams();
    return <NewNotes key={id ?? 'new'} />;
};

const VALID_PROFILE_TABS = new Set(['settings', 'favorites', 'talks', 'notices', 'mailbox', 'quota']);

const ProfileRedirect = () => {
    const [searchParams] = useSearchParams();
    const rawTab = searchParams.get('tab') || '';
    const tab = VALID_PROFILE_TABS.has(rawTab) ? rawTab : '';
    useEffect(() => {
        try {
            sessionStorage.setItem('saudade_open_user_center', '1');
            if (tab) {
                sessionStorage.setItem('saudade_open_user_center_tab', tab);
            } else {
                sessionStorage.removeItem('saudade_open_user_center_tab');
            }
        } catch {
            // Private browsing may disallow sessionStorage.
        }
        window.dispatchEvent(new CustomEvent('saudade-open-user-center', { detail: tab ? { tab } : undefined }));
    }, [tab]);
    return <Navigate to="/" replace />;
};

const router = createBrowserRouter([
    {
        path: '/',
        element: routePage(<App />),
        children: [
            {
                index: true,
                element: routePage(<ContentHome />)
            },
            {
                path: 'about',
                element: routePage(<AboutMe />)
            },
            {
                path: 'support',
                element: routePage(<Support />)
            },
            {
                path: 'profile',
                element: <ProfileRedirect />
            },
            {
                path: "talk",
                element: routePage(<Talk />)
            },
            {
                path: 'category/:id',
                element: routePage(<Categories />)
            },
            {
                path: 'times',
                element: routePage(<Times />)
            },
            {
                path: 'article/:id',
                element: routePage(<ReadArticle />)
            }
        ]
    },
    // Standalone full-screen page: no public header, footer, menus or widget boot.
    {
        path: '*',
        element: <NotFound />
    },
    {
        path: 'login',
        element: routePage(<Login />)
    },
    {
        path: 'guestbook',
        element: <Suspense fallback={<div style={{ minHeight: "100dvh", background: "#081723" }} />}><RiverBoard /></Suspense>
    },
    {
        path: '/dashboard',
        element: <AuthRouter>{routePage(<Dashboard />)}</AuthRouter>,
        children: [
            {
                index: true,
                element: routePage(<Home />)
            },
            {
                path: 'notes',
                element: routePage(<Notes />),
                children: [
                    {
                        index: true,
                        element: routePage(<AllNotes />)
                    },
                    {
                        path: 'newnote/:id?',
                        element: routePage(<NewNotesRoute />),
                    },
                    {
                        path: 'allcategorize',
                        element: routePage(<AllCategorize />)
                    },
                    {
                        path: 'alltags',
                        element: routePage(<AllTag />)
                    }
                ]
            },
            {
                path: 'comments',
                element: routePage(<Comments />)
            },
            {
                path: 'albums',
                element: routePage(<Albums />)
            },
            {
                path: 'users',
                element: routePage(<Users />)
            },
            {
                path: 'support',
                element: routePage(<Support staff />)
            },
            {
                // 旧「留言管理」地址 → 用户管理页（评论管理 Tab 内）
                path: 'talks',
                element: <Navigate to="/dashboard/users" replace />
            },
            {
                path: 'analytics',
                element: routePage(<Analytics />)
            },
            {
                path: 'announcement',
                element: routePage(<AnnouncementManagement />)
            },
            {
                path: 'usercontrol',
                element: routePage(<UserControl />)
            }
        ]
    }
])

// SPA navigation keeps the persistent chat widget mounted.
registerSpaNavigate(router)

export default router
