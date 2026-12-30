import {readFileSync} from 'node:fs'
import {test, expect} from './sandbox'
import type {Page} from '@playwright/test'

test.use({entry: 'article-cover'})
test.beforeEach(async ({page, sandboxURL}) => {
    await page.route(new URL('/loading.svg', sandboxURL).href, route => route.fulfill({contentType: 'image/svg+xml',
        body: readFileSync(new URL('../../public/loading.svg', import.meta.url), 'utf8')}))
})
const portrait = '<svg xmlns="http://www.w3.org/2000/svg" width="300" height="900"><rect width="300" height="900" fill="pink"/><text x="10" y="30">TOP</text><text x="10" y="880">BOTTOM</text></svg>'
async function article(page: Page, cover: string, fields = {}) {
    await page.route('**/api/public/notes/1', route => route.fulfill({json: {code: 200, data: {
        noteKey: 1, noteTitle: '离线封面文章', noteContent: '# 标题\n\n文章正文。', cover,
        description: '文章简介', noteTags: [], status: 'public', authorName: '示例作者',
        authorAvatar: '', createTime: '2026-01-01', updateTime: '2026-01-01', ...fields,
    }}}))
    await page.route('**/api/public/notes/1/view', route => route.fulfill({json: {
        code: 200, data: {views: 1, likes: 0, comments: 0, liked: false},
    }}))
    await page.route('**/api/public/notes/1/comments**', route => route.fulfill({json: {
        code: 200, data: [],
    }}))
}

const mermaidContent = [
    'flowchart LR\n' + Array.from({length: 12}, (_, index) =>
        `n${index}[步骤 ${index} 的完整节点文字]`).join(' --> '),
    'flowchart TD\n' + Array.from({length: 16}, (_, index) =>
        `n${index}[步骤 ${index} 的完整节点文字]`).join(' --> '),
    'flowchart LR\nA[开始] --> B[结束]',
    'sequenceDiagram\nparticipant A as 浏览器\nparticipant B as 服务端\n'
        + Array.from({length: 14}, (_, index) => `A->>B: 请求 ${index}\nB-->>A: 返回完整结果`).join('\n'),
].map(code => '```mermaid\n' + code + '\n```').join('\n\n')

for (const viewport of [{width: 1440, height: 900}, {width: 375, height: 812}, {width: 812, height: 375}]) {
    test.describe(`Mermaid ${viewport.width}×${viewport.height}`, () => {
        test.use({viewport, hasTouch: viewport.width < 769})
        test('自适应 SVG 渲染、自由拖拽平移/防遮挡边距、夜间对比度与沉浸阅读缩放/加宽正常', async ({page, sandboxURL}) => {
            await article(page, '', {noteContent: '# 测试标题\n\n这是一段包含 `inlineCode()` 的正文段落。\n\n```ts\n// 高对比注释示例\nconst answer = 42\n```\n\n' + mermaidContent})
            await page.goto(sandboxURL)
            const diagrams = page.locator('#content .bytemd-mermaid')
            await expect(diagrams.locator('.bytemd-mermaid-canvas > svg')).toHaveCount(4)
            for (let index = 0; index < 4; index++) {
                const diagram = diagrams.nth(index)
                await diagram.scrollIntoViewIfNeeded()
                const inline = await diagram.evaluate(element => {
                    const svg = element.querySelector<SVGSVGElement>('.bytemd-mermaid-canvas > svg')!
                    const bounds = svg.getBoundingClientRect()
                    const view = svg.viewBox.baseVal
                    const vp = element.querySelector<HTMLElement>('.bytemd-mermaid-viewport')!
                    return {
                        width: bounds.width,
                        height: bounds.height,
                        outerOverflow: element.scrollWidth - element.clientWidth,
                        vpHeight: vp.getBoundingClientRect().height,
                        naturalWidth: view.width,
                        naturalHeight: view.height,
                    }
                })
                expect(inline.width).toBeGreaterThan(0)
                expect(inline.height).toBeGreaterThan(0)
                expect(inline.outerOverflow).toBeLessThanOrEqual(1)
                expect(inline.vpHeight).toBeGreaterThanOrEqual(180)
                if (index === 0) {
                    expect(inline.naturalWidth).toBeGreaterThan(viewport.width)
                    expect(await diagram.getAttribute('data-mermaid-renderer')).toBe('adaptive-svg')
                    const initialZoom = Number(await diagram.getAttribute('data-mermaid-zoom'))
                    expect(initialZoom).toBeGreaterThanOrEqual(42)
                    expect(initialZoom).toBeLessThanOrEqual(100)
                    // Minimalist floating icon pill has 4 icon-only controls without noisy header chrome.
                    await expect(diagram.locator('.bytemd-mermaid-controls .bytemd-mermaid-icon-btn')).toHaveCount(4)
                    // Dragging inside the viewport pans the diagram freely, and fit resets pan + zoom.
                    const vpBox = (await diagram.locator('.bytemd-mermaid-viewport').boundingBox())!
                    await page.mouse.move(vpBox.x + 28, vpBox.y + vpBox.height / 2)
                    await page.mouse.down()
                    await page.mouse.move(vpBox.x + 92, vpBox.y + vpBox.height / 2 + 24)
                    await page.mouse.up()
                    expect(await diagram.getAttribute('data-mermaid-pan')).not.toBe('0,0')
                    // Zoom in / reset fit controls work cleanly.
                    await diagram.locator('[data-mermaid-action="zoom-in"]').click()
                    expect(Number(await diagram.getAttribute('data-mermaid-zoom'))).toBeGreaterThan(initialZoom)
                    await diagram.locator('[data-mermaid-action="fit"]').click()
                    expect(Number(await diagram.getAttribute('data-mermaid-zoom'))).toBe(initialZoom)
                    expect(await diagram.getAttribute('data-mermaid-pan')).toBe('0,0')
                    // Clicking the SVG diagram itself does not hijack into the image lightbox.
                    await diagram.locator('.bytemd-mermaid-viewport').click()
                    await expect(page.locator('.md-zoom-overlay')).toHaveCount(0)
                    // Fullscreen opens in a dedicated overlay and exits cleanly via Escape.
                    await diagram.locator('[data-mermaid-action="fullscreen"]').click()
                    await expect(page.locator('.bytemd-mermaid-backdrop .bytemd-mermaid.is-fullscreen')).toBeVisible()
                    await page.keyboard.press('Escape')
                    await expect(page.locator('.bytemd-mermaid-backdrop')).toHaveCount(0)
                }
                if (index === 2) {
                    // Compact diagram has top margin clearance below the top-right floating controls bar.
                    const clearance = await diagram.evaluate(element => {
                        const ctrl = element.querySelector('.bytemd-mermaid-controls')!.getBoundingClientRect()
                        const svg = element.querySelector('.bytemd-mermaid-canvas > svg')!.getBoundingClientRect()
                        return svg.top - ctrl.bottom
                    })
                    expect(clearance).toBeGreaterThanOrEqual(4)
                }
                if (index === 1) expect(inline.naturalHeight).toBeGreaterThan(viewport.height)
            }
            const readingBounds = (await page.locator('.readBody').boundingBox())!
            expect(readingBounds.x).toBeGreaterThanOrEqual(0)
            expect(readingBounds.x + readingBounds.width).toBeLessThanOrEqual(viewport.width + 1)
            const normalContentW = (await page.locator('.readContent').boundingBox())!.width

            // Desktop places independent floating immersive entry directly above TOC; mobile uses FAB.
            if (viewport.width > 1200) {
                const entryBox = (await page.locator('.readImmersiveRailBtn').boundingBox())!
                const tocBox = (await page.locator('.navigation#toc .markdown-navigation').boundingBox())!
                expect(entryBox.y + entryBox.height).toBeLessThanOrEqual(tocBox.y + 1)
                await page.locator('.readImmersiveRailBtn').click()
            } else {
                await page.locator('.readImmersiveFab').click()
            }
            await expect(page.locator('.readContainer')).toHaveAttribute('data-immersive', 'true')
            await expect(page.locator('.immersiveToolbar')).toBeVisible()
            await expect(page.locator('.navigation#toc')).toBeHidden()
            // Desktop immersive mode genuinely widens the reading canvas beyond normal mode.
            if (viewport.width >= 1440) {
                const immersiveContentW = (await page.locator('.readContent').boundingBox())!.width
                expect(immersiveContentW).toBeGreaterThan(normalContentW + 120)
                await page.locator('.immersiveToolbar').getByRole('button', {name: '宽幅'}).click()
                const wideContentW = (await page.locator('.readContent').boundingBox())!.width
                expect(wideContentW).toBeGreaterThan(immersiveContentW + 80)
            }
            // Font size buttons actually scale rendered paragraph font size visibly.
            const pBefore = await page.locator('#content p').first().evaluate(el => parseFloat(getComputedStyle(el).fontSize))
            await page.locator('.immersiveToolbar').getByRole('button', {name: 'A+'}).click()
            const pAfter = await page.locator('#content p').first().evaluate(el => parseFloat(getComputedStyle(el).fontSize))
            expect(pAfter).toBeGreaterThanOrEqual(pBefore + 2.5)
            await page.keyboard.press('Escape')
            await expect(page.locator('.immersiveToolbar')).toHaveCount(0)

            // Theme toggle re-renders all 4 Mermaid SVGs cleanly with readable dark-mode text contrast.
            await page.getByRole('button', {name: '切换主题'}).click()
            await expect(page.locator('.frontDark')).toBeVisible()
            await expect(diagrams.locator('.bytemd-mermaid-canvas > svg')).toHaveCount(4)
            for (let index = 0; index < 4; index++) {
                expect(await diagrams.nth(index).evaluate(element => element.scrollWidth - element.clientWidth)).toBeLessThanOrEqual(1)
            }
            const darkSeqFill = await diagrams.nth(3).locator('.bytemd-mermaid-canvas > svg text.messageText').first().evaluate(el => getComputedStyle(el).fill)
            expect(darkSeqFill).toMatch(/rgb\((2[2-5]\d),\s*(2[3-5]\d),\s*(2[3-5]\d)\)/)
        })
    })
}

for (const fit of ['contain', 'cover'] as const) {
    test(`article ${fit} cover persists through a real theme change without video`, async ({page, sandboxURL}) => {
        await page.emulateMedia({reducedMotion: 'no-preference'})
        await article(page, '/article-cover.svg', {coverFit: fit,
            coverFocusX: 0.2, coverFocusY: 0.8, coverZoom: 1.3})
        let imageRequests = 0
        await page.route('**/article-cover.svg', route => {
            imageRequests++
            return route.fulfill({contentType: 'image/svg+xml', body: portrait})
        })
        await page.goto(sandboxURL)
        const image = page.locator('.readCoverMedia > .asset-image > img')
        await expect(image).toBeVisible()
        await expect(image).toHaveJSProperty('naturalHeight', 900)
        await expect(image).toHaveCSS('object-fit', fit)
        await expect(page.locator('.readCover video')).toHaveCount(0)
        await expect(page.locator('img[src=""]')).toHaveCount(0)
        const initial = await image.elementHandle()
        expect(initial).not.toBeNull()
        if (fit === 'cover') await expect(image).toHaveCSS('object-position', '20% 80%')
        await page.getByRole('button', {name: '切换主题'}).click()
        await expect(page.locator('.frontDark')).toBeVisible()
        await expect(image).toHaveAttribute('src', '/article-cover.svg')
        await expect(image).toHaveCSS('object-fit', fit)
        expect(await initial!.evaluate(element => element.isConnected)).toBe(true)
        expect(imageRequests).toBe(1)
        await expect(page.locator('.readCover video')).toHaveCount(0)
        await expect(page.getByRole('heading', {name: '离线封面文章', exact: true})).toBeVisible()
    })
}

for (const cover of ['', '/broken-cover.png']) {
    test(`missing or failed cover keeps a stable readable fallback: ${cover || 'empty'}`, async ({page, sandboxURL}) => {
        await article(page, cover)
        if (cover) {
            await page.route('**/broken-cover.png', route => route.fulfill({status: 404, body: ''}))
            await page.route('**/api/monitor/log', route => {
                expect(route.request().method()).toBe('POST')
                const payload = route.request().postDataJSON()
                expect(payload.type).toBe('resource_error')
                expect(new URL(payload.url).pathname).toBe('/broken-cover.png')
                return route.fulfill({json: {code: 200}})
            })
        }
        await page.goto(sandboxURL)
        const fallback = page.locator('.readCoverFallback')
        await expect(fallback).toBeVisible()
        await expect(page.locator('.readCoverMedia > .asset-image > img, .readCover video')).toHaveCount(0)
        const background = await fallback.evaluate(element => getComputedStyle(element).backgroundImage)
        expect(background).not.toBe('none')
        await page.getByRole('button', {name: '切换主题'}).click()
        await expect(page.locator('.frontDark')).toBeVisible()
        await expect(fallback).toHaveCSS('background-image', background)
        await expect(page.getByRole('heading', {name: '离线封面文章', exact: true})).toBeVisible()
    })
}

test('article header renders the provided author without an unrelated fallback', async ({page, sandboxURL}) => {
    await article(page, '', {authorName: '本文作者', authorAvatar: '/article-author.svg'})
    await page.route('**/article-author.svg', route => route.fulfill({
        contentType: 'image/svg+xml', body: portrait,
    }))
    await page.goto(sandboxURL)
    await expect(page.locator('.readAuthorName')).toHaveText('本文作者')
    await expect(page.locator('.readAuthor img')).toHaveAttribute('src', '/article-author.svg')
    await expect(page.locator('.readAuthor img')).toHaveJSProperty('naturalWidth', 300)
    await expect(page.locator('img[src=""]')).toHaveCount(0)
})

test('a held lazy route shows centered existing loading art without visible status text', async ({page, sandboxURL}) => {
    await page.route('**/loading.svg', route => route.fulfill({contentType: 'image/svg+xml',
        body: readFileSync(new URL('../../public/loading.svg', import.meta.url), 'utf8')}))
    await page.goto(`${sandboxURL}#pending-route`)
    const status = page.getByRole('status', {name: '正在加载页面'})
    await expect(status).toBeVisible()
    await expect(status).toHaveText('')
    const image = status.locator('img')
    await expect(image).toHaveJSProperty('naturalWidth', 80)
    const layout = await image.evaluate(element => {
        const bounds = element.getBoundingClientRect()
        const parent = element.parentElement!.getBoundingClientRect()
        return {centerX: Math.abs(bounds.left + bounds.width/2 - (parent.left + parent.width/2)),
            centerY: Math.abs(bounds.top + bounds.height/2 - (parent.top + parent.height/2)),
            height: parent.height, viewport: innerHeight}
    })
    expect(layout.centerX).toBeLessThan(1)
    expect(layout.centerY).toBeLessThan(1)
    expect(layout.height).toBeGreaterThanOrEqual(layout.viewport*0.4)
    await expect(page.locator('body')).not.toContainText(/正在加载页面|Loading\.\.\./)
    await page.evaluate(() => window.finishRouteLoad?.())
    await expect(page.getByRole('heading', {name: '页面已就绪'})).toBeVisible()
    await expect(status).toHaveCount(0)
})

test('real cover pending art unmounts on error, retries the same URL and stops after load', async ({page, sandboxURL}) => {
    await page.emulateMedia({reducedMotion: 'no-preference'})
    await article(page, '/pending-cover.svg')
    const requests: string[] = []
    let releaseFailure!: () => void, releaseSuccess!: () => void
    const failure = new Promise<void>(resolve => {releaseFailure = resolve})
    const success = new Promise<void>(resolve => {releaseSuccess = resolve})
    await page.route('**/api/monitor/log', route => route.fulfill({json: {code: 200}}))
    await page.route('**/pending-cover.svg', async route => {
        requests.push(route.request().url())
        if (requests.length === 1) {
            await failure
            return route.fulfill({status: 404, body: ''})
        }
        await success
        return route.fulfill({contentType: 'image/svg+xml', body: portrait})
    })
    await page.goto(sandboxURL, {waitUntil: 'domcontentloaded'})
    const cover = page.locator('.readCover')
    const pending = cover.locator('.asset-image-pending')
    await expect(pending).toBeVisible()
    await expect(pending.locator('img')).toHaveAttribute('src', '/loading.svg')
    await expect(pending.locator('img')).toHaveCSS('width', '40px')
    await expect(pending.locator('img')).toHaveCSS('height', '40px')
    await expect(cover.locator('.sweep-loading')).toHaveCount(0)
    const bounds = await cover.boundingBox()
    releaseFailure()
    await expect(cover.getByRole('button', {name: '重新加载图片：文章封面'})).toBeVisible()
    await expect(pending).toHaveCount(0)
    await expect(cover.locator('.readCoverFallback')).toBeVisible()
    await cover.getByRole('button', {name: '重新加载图片：文章封面'}).click()
    await expect(pending).toBeVisible()
    await expect.poll(async () => Math.abs((await cover.boundingBox())!.height - bounds!.height)).toBeLessThan(0.1)
    releaseSuccess()
    await expect(cover.getByRole('img', {name: '文章封面'})).toHaveJSProperty('naturalHeight', 900)
    await expect(pending).toHaveCount(0)
    expect(requests).toHaveLength(2)
    expect(requests[0]).toBe(requests[1])
    await expect(cover.locator('.asset-image')).toHaveAttribute('aria-busy', 'false')
    expect(await cover.evaluate(element => element.getAnimations({subtree: true})
        .filter(animation => animation instanceof CSSAnimation && animation.animationName === 'saudade-sweep-loading').length)).toBe(0)
})

test('article data loading preserves the Bongo Cat visual and unmounts when ready', async ({page, sandboxURL}) => {
    let release!: () => void
    const waiting = new Promise<void>(resolve => {release = resolve})
    await article(page, '')
    await page.route('**/api/public/notes/1', async route => {
        await waiting
        return route.fulfill({json: {code: 200, data: {noteKey: 1, noteTitle: '等待后就绪',
            noteContent: '文章正文。', cover: '', description: '', noteTags: [], status: 'public',
            authorName: '示例作者', authorAvatar: '', createTime: '2026-01-01', updateTime: '2026-01-01'}}})
    })
    await page.goto(sandboxURL, {waitUntil: 'domcontentloaded'})
    const status = page.getByRole('status', {name: '正在加载文章'})
    const art = status.locator('.readPendingArt')
    await expect(art).toBeVisible()
    await expect(art).toHaveJSProperty('naturalWidth', 784)
    await expect(status.locator('.sweep-loading')).toHaveCount(0)
    await expect(status).toHaveText('')
    expect(await art.evaluate(image => (image as HTMLImageElement).src)).toContain('image/svg+xml')
    release()
    await expect(page.getByRole('heading', {name: '等待后就绪'})).toBeVisible()
    await expect(status).toHaveCount(0)
    await expect(page.locator('.sweep-loading')).toHaveCount(0)
})


for (const width of [375, 1440]) {
    test(`detail cover keeps a 2.6:1 image and full untruncated title at ${width}px`, async ({page, sandboxURL}) => {
        await page.setViewportSize({width, height: 900})
        const longTitle = 'Saudade Blog Agent 写入安全：身份委托、人工确认、幂等账本与跨仓防线全解析'
        await article(page, '/ratio-cover.svg', {coverFit: 'cover', noteTitle: longTitle})
        await page.route('**/ratio-cover.svg', route => route.fulfill({contentType: 'image/svg+xml', body: portrait}))
        await page.goto(sandboxURL)
        const frame = page.locator('.readCoverMedia')
        await expect(frame.getByRole('img', {name: '文章封面'})).toHaveJSProperty('naturalHeight', 900)
        await expect.poll(async () => {
            const info = await page.locator('.readInfo').boundingBox()
            return !!info && info.x >= 0 && info.x + info.width <= width + 1
        }).toBe(true)
        const media = await frame.boundingBox()
        const info = await page.locator('.readInfo').boundingBox()
        expect(media && info).toBeTruthy()
        expect(Math.abs(media!.width / media!.height - 2.6)).toBeLessThan(0.02)
        expect(info!.x).toBeGreaterThanOrEqual(0)
        expect(info!.x + info!.width).toBeLessThanOrEqual(width + 1)
        const heading = page.locator('.readInfo .readMain h1')
        await expect(heading).toHaveText(longTitle)
        expect(await heading.evaluate(el => ({
            clamp: getComputedStyle(el).webkitLineClamp,
            clipped: el.scrollHeight > el.clientHeight + 2,
        }))).toEqual({clamp: 'none', clipped: false})
        if (width < 768) expect(info!.y).toBeGreaterThanOrEqual(media!.y + media!.height)
        else expect(info!.y).toBeGreaterThanOrEqual(media!.y)
    })
}
