import {readFileSync} from 'node:fs';
import path from 'node:path';
import type {Plugin} from 'vite';

const VIRTUAL_ID = 'virtual:site-tours-manifest';
const RESOLVED_VIRTUAL_ID = '\0' + VIRTUAL_ID;

/**
 * Exposes `frontend/public/site-tours.json` as a typed virtual module so both
 * runtime builds and Vitest tests share a single source of truth with zero
 * duplicated fallback copy and no Vite public-dir import warnings.
 */
export function siteToursManifestPlugin(frontendRoot: string): Plugin {
    const manifestPath = path.resolve(frontendRoot, 'public/site-tours.json');
    return {
        name: 'saudade-site-tours-manifest',
        resolveId(id) {
            if (id === VIRTUAL_ID) return RESOLVED_VIRTUAL_ID;
            return null;
        },
        load(id) {
            if (id !== RESOLVED_VIRTUAL_ID) return null;
            const raw = readFileSync(manifestPath, 'utf8');
            // Validate JSON syntax at build time so malformed manifests fail fast.
            JSON.parse(raw);
            return `export default ${raw.trim()};\n`;
        },
        handleHotUpdate(ctx) {
            if (path.resolve(ctx.file) !== manifestPath) return;
            const mod = ctx.server.moduleGraph.getModuleById(RESOLVED_VIRTUAL_ID);
            if (mod) {
                ctx.server.moduleGraph.invalidateModule(mod);
                return [mod];
            }
            return undefined;
        },
    };
}
