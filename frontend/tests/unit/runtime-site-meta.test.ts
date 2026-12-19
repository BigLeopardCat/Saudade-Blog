import { afterEach, describe, expect, it, vi } from 'vitest';

const stubBuildGlobals = () => {
    vi.stubGlobal('__SITE_URL__', 'http://localhost:5173');
    vi.stubGlobal('__SITE_AUTHOR__', '');
    vi.stubGlobal('__SITE_TITLE__', '个人博客');
    vi.stubGlobal('__SITE_DESCRIPTION__', '本站开发地址，尚未配置站点描述。');
    vi.stubGlobal('__SITE_KEYWORDS__', '');
};

describe('runtime site metadata bootstrap', () => {
    afterEach(() => {
        document.getElementById('saudade-site-meta')?.remove();
        delete (window as Window & { __SAUDADE_SITE__?: unknown }).__SAUDADE_SITE__;
        vi.resetModules();
    });

    it('prefers server-injected JSON script over build-time placeholders', async () => {
        stubBuildGlobals();
        const script = document.createElement('script');
        script.id = 'saudade-site-meta';
        script.type = 'application/json';
        script.textContent = JSON.stringify({
            url: 'https://example.org/',
            title: 'Dynamic Blog',
            description: 'Live DB description',
            author: 'Alice',
        });
        document.head.appendChild(script);

        const mod = await import('../../src/utils/siteUrl');
        expect(mod.SITE_URL).toBe('https://example.org');
        expect(mod.SITE_TITLE).toBe('Dynamic Blog');
        expect(mod.SITE_DESCRIPTION).toBe('Live DB description');
        expect(mod.SITE_AUTHOR).toBe('Alice');
    });

    it('falls back to build-time constants when script is missing or malformed', async () => {
        stubBuildGlobals();
        const script = document.createElement('script');
        script.id = 'saudade-site-meta';
        script.type = 'application/json';
        script.textContent = '{invalid-json';
        document.head.appendChild(script);

        const mod = await import('../../src/utils/siteUrl');
        expect(mod.SITE_URL).toBe('http://localhost:5173');
        expect(mod.SITE_TITLE).toBe('个人博客');
        expect(mod.SITE_DESCRIPTION).toBe('本站开发地址，尚未配置站点描述。');
        expect(mod.SITE_AUTHOR).toBe('');
    });
});
