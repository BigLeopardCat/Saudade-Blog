import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import CoverCropModal from '../../src/components/CoverCropModal'

vi.mock('react-easy-crop', () => ({
  default: () => <div data-testid="mock-cropper" />,
}))

describe('CoverCropModal non-destructive text overlay', () => {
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
    const origCreate = document.createElement.bind(document)
    vi.spyOn(document, 'createElement').mockImplementation(((tag: string, options?: ElementCreationOptions) => {
      const el = origCreate(tag, options)
      if (tag.toLowerCase() === 'img') {
        Object.defineProperty(el, 'naturalWidth', { value: 1600, configurable: true })
        Object.defineProperty(el, 'naturalHeight', { value: 900, configurable: true })
        Object.defineProperty(el, 'src', {
          set() {
            queueMicrotask(() => {
              ;(el as HTMLImageElement).onload?.(new Event('load'))
            })
          },
          get() {
            return '/cover.png'
          },
          configurable: true,
        })
      }
      return el
    }) as typeof document.createElement)
  })

  it('edits cover text overlay non-destructively and returns normalized payload on confirm', async () => {
    const onConfirm = vi.fn()
    render(
      <CoverCropModal
        open
        src="/cover.png"
        article={{ noteTitle: '深入理解 MMIO 原理', description: '测试摘要' }}
        onCancel={vi.fn()}
        onConfirm={onConfirm}
      />,
    )

    // Switch to the non-destructive text overlay tab.
    fireEvent.click(await screen.findByRole('tab', { name: /封面文字/ }))

    // Click quick-fill button to copy article title into overlay title.
    fireEvent.click(screen.getByRole('button', { name: '填入文章标题' }))
    const titleInput = screen.getByLabelText('主文案（不修改原图）') as HTMLInputElement
    expect(titleInput.value).toBe('深入理解 MMIO 原理')

    const subInput = screen.getByLabelText('副文案 / 系列角标（可选）')
    fireEvent.change(subInput, { target: { value: '嵌入式笔记 · 01' } })

    // Enable detail hero banner display switch.
    const detailSwitch = screen.getByRole('switch')
    fireEvent.click(detailSwitch)

    // Confirm button becomes enabled after mock image dimensions load.
    const okBtn = screen.getByRole('button', { name: /确\s*定/ }) as HTMLButtonElement
    await waitFor(() => expect(okBtn.disabled).toBe(false))
    fireEvent.click(okBtn)

    expect(onConfirm).toHaveBeenCalledTimes(1)
    const result = onConfirm.mock.calls[0][0]
    expect(result.dirty.overlay).toBe(true)
    expect(result.overlay).toMatchObject({
      title: '深入理解 MMIO 原理',
      subtitle: '嵌入式笔记 · 01',
      showOnDetail: true,
    })
  })
})
