import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import UserCenterSearch from '../../src/components/UserCenter/UserCenterSearch';

describe('UserCenterSearch', () => {
    it('matches across personal tabs and protects sensitive message bodies', () => {
        const onOpenArticle = vi.fn();
        const onOpenNotice = vi.fn();
        const onOpenMail = vi.fn();
        const onOpenDraft = vi.fn();
        const onOpenTalk = vi.fn();
        const onScopeChange = vi.fn();

        const props = {
            scope: 'all' as const,
            onScopeChange,
            loading: false,
            favorites: [{ noteId: 7, title: 'Rust 索引优化实践', status: 'public', createdAt: '2026-12-30T10:00:00' }],
            talks: [{ id: 11, title: '', v: 0, author: 'Sora', cat: '愿', content: '祝 Rust 服务稳定运行', approved: 1, createdAt: '2026-12-30T11:00:00', src: 'board' as const }],
            notices: [
                { id: 21, type: 'notice' as const, title: '安全恢复通知', content: 'SECRET_RECOVERY_TOKEN_999', isRead: false, isSensitive: true, createdAt: '2026-12-30T12:00:00' },
                { id: 22, type: 'announcement' as const, title: '站点升级', content: '新增 Rust 索引支持', isRead: true, isSensitive: false, createdAt: '2026-12-30T12:05:00' },
            ],
            mailbox: {
                unread: 1,
                inbox: [{ id: 31, fromUserId: 1, toUserId: 2, peerName: '管理员', title: '私密发件', content: 'TOP_SECRET_BODY_XYZ', isRead: false, isSensitive: true, createdAt: '2026-12-30T12:10:00' }],
                outbox: [{ id: 32, fromUserId: 2, toUserId: 1, peerName: 'Sora', title: '关于 Rust', content: '请教一下查询优化', isRead: true, isSensitive: false, createdAt: '2026-12-30T12:15:00' }],
            },
            drafts: [{ id: 41, toUsername: 'admin', title: 'Rust 草稿', content: '还没写完', createdAt: '2026-12-30T12:20:00', updatedAt: '2026-12-30T12:20:00' }],
            onOpenArticle,
            onOpenTalk,
            onOpenNotice,
            onOpenMail,
            onOpenDraft,
        };

        const { rerender } = render(<UserCenterSearch {...props} query="Rust" />);
        expect(screen.getByText(/收藏 \(1\)/)).toBeTruthy();
        expect(screen.getByText(/留言 \(1\)/)).toBeTruthy();
        expect(screen.getByText(/通知 \(1\)/)).toBeTruthy();
        expect(screen.getByText(/信箱 \(1\)/)).toBeTruthy();
        expect(screen.getByText(/草稿箱 \(1\)/)).toBeTruthy();

        fireEvent.click(screen.getByText('索引优化实践', { exact: false }).closest('button')!);
        expect(onOpenArticle).toHaveBeenCalledWith(7);

        // Sensitive body text must NEVER match or leak in search snippets.
        rerender(<UserCenterSearch {...props} query="SECRET_RECOVERY_TOKEN_999" />);
        expect(screen.getByText('没有找到匹配的个人记录')).toBeTruthy();

        // Matching a sensitive notice by its title is allowed, but hides body behind the privacy label.
        rerender(<UserCenterSearch {...props} query="安全恢复通知" />);
        expect(screen.getByText('私密内容，点击查看详情')).toBeTruthy();
        expect(screen.queryByText(/SECRET_RECOVERY_TOKEN_999/)).toBeNull();
    });
});


describe('AdminSearchModal focus-restore regression guard', () => {
    it('Dashboard search trigger never opens modal on focus and AdminSearchModal disables focusTriggerAfterClose', async () => {
        const fs = await import('node:fs');
        const path = await import('node:path');
        const dashSrc = fs.readFileSync(
            path.resolve(__dirname, '../../src/pages/Dashboard/index.tsx'),
            'utf8',
        );
        const modalSrc = fs.readFileSync(
            path.resolve(__dirname, '../../src/components/AdminSearchModal/index.tsx'),
            'utf8',
        );
        // Must not call setSearchModalOpen(true) inside onFocus of sidebar search input (causes close -> focus restore -> reopen loop).
        expect(dashSrc).not.toMatch(/onFocus=\{\(\)\s*=>\s*\{[\s\S]{0,120}setSearchModalOpen\(true\)/);
        expect(modalSrc).toContain('focusTriggerAfterClose={false}');
    });
});
