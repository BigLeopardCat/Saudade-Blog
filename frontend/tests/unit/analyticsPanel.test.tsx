import { fireEvent, render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import Analytice from '../../src/pages/Dashboard/Analytics'

vi.mock('../../src/pages/Dashboard/Analytics/TrendChart', () => ({
  default: ({ data }: { data: unknown[] }) => (
    <div data-testid="mock-trend-chart" data-points={data.length} />
  ),
}))

vi.mock('../../src/theme', () => ({
  useIsDarkMode: () => false,
}))

const mockNoteStats = vi.fn()
const mockNotePeriods = vi.fn()
const mockUserStats = vi.fn()
const mockSupportStats = vi.fn()

vi.mock('../../src/apis/adminApi', () => ({
  useNoteStatsReportQuery: () => mockNoteStats(),
  useNotePeriodReportQuery: () => mockNotePeriods(),
  useUserStatsReportQuery: () => mockUserStats(),
  useSupportStatsReportQuery: () => mockSupportStats(),
}))

describe('Dashboard Analytics panel', () => {
  beforeEach(() => {
    Object.defineProperty(window, 'matchMedia', {
      writable: true,
      configurable: true,
      value: (query: string) => ({
        matches: false,
        media: query,
        onchange: null,
        addListener: vi.fn(),
        removeListener: vi.fn(),
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
        dispatchEvent: vi.fn(),
      }),
    })
  })

  it('renders KPI grid, Top 10 badges, 30-day summary pills, and switches tabs cleanly', async () => {
    mockNoteStats.mockReturnValue({
      isFetching: false,
      isError: false,
      refetch: vi.fn(),
      data: {
        generatedAt: '2026-12-30 02:00',
        totalViews: 1280,
        totalLikes: 96,
        totalFavorites: 42,
        totalComments: 18,
        topViewed: [{ noteId: 101, title: 'Rust 异步实战', views: 520, likes: 40, favorites: 20, comments: 8 }],
        topLiked: [{ noteId: 102, title: 'LangGraph 架构', views: 300, likes: 55, favorites: 12, comments: 5 }],
        topFavorited: [],
        topCommented: [],
        daily: [
          { date: '2026-12-28', views: 40, likes: 3, favorites: 2, comments: 1 },
          { date: '2026-12-29', views: 60, likes: 5, favorites: 1, comments: 2 },
        ],
        dailyWindow: { start: '2026-11-30', end: '2026-12-29' },
      },
    })
    mockNotePeriods.mockReturnValue({
      isFetching: false,
      isError: false,
      refetch: vi.fn(),
      data: {
        generatedAt: '2026-12-30 02:00',
        since: '2026-11-01',
        periods: [
          { key: '2026-W52', label: '2026 年第 52 周', partial: true, views: 100, likes: 8, favorites: 3, comments: 3, topNotes: [] },
        ],
      },
    })
    mockUserStats.mockReturnValue({
      isFetching: false,
      isError: false,
      refetch: vi.fn(),
      data: {
        generatedAt: '2026-12-30 02:00',
        roleCounts: [{ role: 'admin', count: 1 }, { role: 'user', count: 12 }],
        totalUsers: 13,
        totalConversations: 30,
        totalMessages: 210,
        totalExecutions: 40,
        totalComments: 18,
        activeUsers7d: 5,
        activeUsers30d: 9,
        listedUsers: 5,
        users: [],
      },
    })
    mockSupportStats.mockReturnValue({
      isFetching: false,
      isError: false,
      refetch: vi.fn(),
      data: {
        generatedAt: '2026-12-30 02:00',
        totalCases: 10,
        openCases: 2,
        waitingStaff: 1,
        waitingUser: 1,
        resolvedCases: 8,
        ticketsCount: 6,
        questionsCount: 4,
        cases7d: 3,
        cases30d: 10,
        ratedCount: 5,
        avgRating: 4.8,
        categoryCounts: [{ category: 'general', count: 6, open: 1, resolved: 5 }],
        ratingDistribution: [{ stars: 5, count: 4 }, { stars: 4, count: 1 }],
        daily: [{ date: '2026-12-29', created: 2, resolved: 1 }],
        recentCases: [],
      },
    })

    const { container } = render(
      <MemoryRouter initialEntries={['/dashboard/analytics']}>
        <Analytice />
      </MemoryRouter>,
    )

    expect(screen.getByText('数据统计')).toBeTruthy()
    expect(screen.getByText('总阅读量')).toBeTruthy()
    expect(screen.getByText('Rust 异步实战')).toBeTruthy()
    expect(container.querySelector('.akRankNo.is-top-1')).not.toBeNull()
    expect(screen.getAllByText('阅读 100').length).toBeGreaterThanOrEqual(2)
    expect(await screen.findByTestId('mock-trend-chart')).toBeTruthy()

    // Switch to Support Report tab and verify rating distribution bars render cleanly.
    fireEvent.click(screen.getByRole('tab', { name: '工单报表' }))
    expect(await screen.findByText('服务满意度分布')).toBeTruthy()
    expect(container.querySelectorAll('.akRatingRank li').length).toBe(2)
  })
})
