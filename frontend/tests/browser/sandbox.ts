/** Real component bundles and isolated loopback files; external requests require explicit stubs. */
import http from 'node:http'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { build } from 'esbuild'
import { readFileSync } from 'node:fs'
import { compile } from 'sass'
import { test as base, expect } from '@playwright/test'

type Entry = 'reader-theme' | 'featured-rail' | 'reader-outline' | 'sakura-home' | 'admin-notes' | 'comment-manage' | 'sweep-loading' | 'asset-image' | 'article-cover' | 'weather' | 'seo' | 'image-viewer' | 'dashboard-pages' | 'gallery' | 'home-hero' | 'user-center' | 'axios' | 'announcement' | 'tags' | 'categories' | 'public-header' | 'users' | 'announcement-popup' | 'dashboard-users' | 'sticker-picker' | 'note-editor' | 'article-collaboration' | 'article-publication' | 'cover-display' | 'article-grid' | 'editor-images' | 'r2-settings' | 'support'
const frontend = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..')
const bundles = new Map<string, Promise<{ script: string; css: string }>>()

function bundle(entry: Entry, cdnBaseURL: string): Promise<{ script: string; css: string }> {
  const key = JSON.stringify([entry, cdnBaseURL])
  const cached = bundles.get(key)
  if (cached) return cached
  const result = build({
    absWorkingDir: frontend,
    entryPoints: [`tests/browser/entries/${entry}.tsx`],
    bundle: true,
    format: 'iife',
    loader: { '.mp4': 'empty', '.woff': 'dataurl', '.woff2': 'dataurl', '.ttf': 'dataurl', '.gif': 'dataurl', '.png': 'dataurl', '.jpg': 'dataurl', '.jpeg': 'dataurl', '.webp': 'dataurl', '.svg': 'dataurl' },
    jsx: 'automatic',
    write: false,
    outfile: 'browser-bundle.js',
    plugins: [{ name: 'real-sass', setup(builder) {
      builder.onResolve({ filter: /^virtual:site-tours-manifest$/ }, () => ({ path: 'virtual:site-tours-manifest', namespace: 'site-tours' }))
      builder.onLoad({ filter: /.*/, namespace: 'site-tours' }, () => ({ contents: `export default ${readFileSync(path.join(frontend, 'public/site-tours.json'), 'utf8')}`, loader: 'js' }))
      builder.onLoad({filter: /\.mp4$/}, () => ({contents: 'export default undefined', loader: 'js'}))
      builder.onLoad({ filter: /\.(sass|scss)$/ }, args => ({ contents: compile(args.path).css, loader: 'css', resolveDir: path.dirname(args.path) }))
    } }],
    define: {
      'import.meta.env': JSON.stringify({
        VITE_HTTP_BASEURL: '', VITE_CDN_BASEURL: cdnBaseURL, MODE: 'production',
        DEV: false, PROD: true, BASE_URL: '/',
      }),
      'process.env.NODE_ENV': '"production"',
      '__SITE_URL__': '"https://example.test"',
      '__SITE_TITLE__': '"示例博客"',
      '__SITE_DESCRIPTION__': '"博客简介"',
      '__SITE_AUTHOR__': '"示例作者"',
      '__SITE_KEYWORDS__': '""',
    },
  }).then(result => ({ script: result.outputFiles.find(file => file.path.endsWith('.js'))!.text, css: result.outputFiles.find(file => file.path.endsWith('.css'))?.text || '' }))
  bundles.set(key, result)
  return result
}

export const test = base.extend<{ entry: Entry; cdnBaseURL: string; sandboxURL: string }>({
  entry: ['axios', { option: true }],
  cdnBaseURL: ['', { option: true }],
  sandboxURL: async ({ entry, cdnBaseURL, page }, provide) => {
    const { script, css } = await bundle(entry, cdnBaseURL)
    const files: Record<string, { type: string; body: string }> = {
      '/': { type: 'text/html', body: '<!doctype html><html lang="zh-CN"><meta charset="utf-8"><link rel="stylesheet" href="/bundle.css"><style>body{margin:0;font-family:"Noto Sans CJK SC",sans-serif}</style><div id="root"></div><script src="/bundle.js"></script></html>' },
      '/bundle.js': { type: 'text/javascript', body: script },
      '/bundle.css': { type: 'text/css', body: css },
      '/site-tours.json': { type: 'application/json', body: readFileSync(path.join(frontend, 'public/site-tours.json'), 'utf8') },
      '/login': { type: 'text/html', body: '<!doctype html><html lang="zh-CN"><title>登录落点</title><body>登录落点</body></html>' },
    }
    if (entry === 'seo') {
      // Preserve the real static head to catch duplicate fallback metadata.
      files['/'].body = readFileSync(path.join(frontend, 'index.html'), 'utf8')
        .replace(/<script type="module"[^>]*><\/script>/, '<script src="/bundle.js"></script>')
        .replace(/<link[^>]+(?:rel="(?:stylesheet|icon|shortcut icon|apple-touch-icon)")[^>]*>/g, '')
        .replaceAll('__SITE_URL__', 'https://example.test')
        .replaceAll('__SITE_TITLE__', '示例博客')
        .replaceAll('__SITE_DESCRIPTION__', '博客简介')
        .replaceAll('__SITE_AUTHOR__', '示例作者')
        .replaceAll('__SITE_KEYWORDS__', '');
    }
    if (entry === 'public-header') {
      // Inject the real lazy-route styles only after the public header has mounted.
      files['/dashboard-overview.css'] = { type: 'text/css', body:
        compile(path.join(frontend, 'src/pages/Dashboard/index.css')).css + '\n' +
        compile(path.join(frontend, 'src/pages/Dashboard/Home/index.sass')).css }
    }
    const server = http.createServer((req, res) => {
      const key = req.url || ''
      const file = Object.prototype.hasOwnProperty.call(files, key) ? files[key] : undefined
      if (!file || req.method !== 'GET') { res.writeHead(404).end(); return }
      res.writeHead(200, { 'Content-Type': `${file.type}; charset=utf-8` }).end(file.body)
    })
    const unexpected: string[] = []
    const errors: string[] = []
    page.on('pageerror', error => errors.push(error.message))
    try {
      await new Promise<void>((resolve, reject) => {
        server.once('error', reject)
        server.listen(0, '127.0.0.1', resolve)
      })
      const address = server.address()
      if (!address || typeof address === 'string') throw new Error('Sandbox did not bind a port')
      const origin = `http://127.0.0.1:${address.port}`
      await page.route('**/*', async route => {
        const url = new URL(route.request().url())
        if (url.pathname === '/api/public/pinned-announcements' && route.request().method() === 'GET') {
          await route.fulfill({json: {code: 200, data: []}})
        } else if (url.href === 'https://get.geojs.io/v1/ip/geo.json' && route.request().method() === 'GET') {
          // Layout fixtures have no IP location; weather-specific tests supply a city.
          await route.fulfill({headers: {'Access-Control-Allow-Origin': '*'}, json: {country_code: 'CN'}})
        } else if (url.origin === origin && Object.prototype.hasOwnProperty.call(files, url.pathname)) {
          await route.continue()
        } else {
          unexpected.push(`${route.request().method()} ${url.href}`)
          await route.abort('blockedbyclient')
        }
      })
      await provide(`${origin}/`)
      expect(unexpected, 'all network requests must be explicitly stubbed').toEqual([])
      expect(errors, 'no uncaught browser errors').toEqual([])
    } finally {
      server.closeAllConnections()
      await new Promise<void>((resolve) => server.close(() => resolve()))
    }
  },
})
export { expect } from '@playwright/test'
