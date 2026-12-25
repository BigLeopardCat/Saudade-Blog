import { render, screen } from '@testing-library/react';
import { Provider } from 'react-redux';
import { beforeAll, describe, expect, it, vi } from 'vitest';
import store from '../../src/store';
import SearchButton from '../../src/components/Buttons/SearchButton';
import Comments from '../../src/pages/Dashboard/Talks';

beforeAll(() => {
    if (!window.matchMedia) {
        Object.defineProperty(window, 'matchMedia', {
            writable: true,
            value: vi.fn().mockImplementation((query: string) => ({
                matches: false,
                media: query,
                onchange: null,
                addListener: vi.fn(),
                removeListener: vi.fn(),
                addEventListener: vi.fn(),
                removeEventListener: vi.fn(),
                dispatchEvent: vi.fn(),
            })),
        });
    }
});

vi.mock('../../src/apis/TalkMethods.tsx', () => ({
    getTalkList: vi.fn().mockResolvedValue({
        status: 200,
        data: {
            code: 200,
            data: [
                {
                    talkKey: 1,
                    talkTitle: '第一条说说',
                    content: '测试正文内容',
                    nickname: 'Saudade',
                    avatar: '',
                    createTime: '2026-12-19 20:00:00',
                    updateTime: '2026-12-19 20:00:00',
                },
            ],
        },
    }),
    createTalk: vi.fn(),
    updateTalkById: vi.fn(),
    delTalkById: vi.fn(),
}));

describe('Dashboard Talks (/dashboard/comments) & SearchButton', () => {
    it('renders SearchButton safely when style prop is omitted', () => {
        render(<SearchButton />);
        expect(screen.getByPlaceholderText('search')).toBeTruthy();
    });

    it('renders /dashboard/comments Talks page and loads talk cards without crashing', async () => {
        render(<Provider store={store}><Comments /></Provider>);
        expect(await screen.findByText('第一条说说')).toBeTruthy();
        expect(screen.getByText('测试正文内容')).toBeTruthy();
    });
});
