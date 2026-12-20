export const DASHBOARD_NAV_ITEMS = [
    { index: 1, name: '主页', icon: 'icon-shouyefill', to: '', active: false },
    {
        index: 2,
        name: '笔记',
        icon: 'icon-bianji2',
        to: 'notes',
        active: false,
        children: [
            { index: 201, name: '全部文章', to: 'allnotes' },
            { index: 202, name: '编辑文章', to: 'newnote' },
            { index: 203, name: '全部分类', to: 'allcategorize' },
            { index: 204, name: '全部标签', to: 'alltags' },
        ],
    },
    { index: 3, name: '说说', icon: 'icon-pinglun2', to: 'comments', active: false },
    { index: 4, name: '图库', icon: 'icon-xiangce', to: 'albums', active: false },
    { index: 5, name: '公告', icon: 'svg-announcement', to: 'announcement', active: false },
    { index: 6, name: '用户管理', icon: 'svg-user-list', to: 'users', active: false },
    { index: 7, name: '数据板', icon: 'icon-zhexiantu', to: 'analytics', active: false },
    { index: 9, name: '帮助与支持', icon: 'svg-support-desk', to: 'support', active: false },
] as const;
