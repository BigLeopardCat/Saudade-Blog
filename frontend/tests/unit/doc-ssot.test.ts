import {readFileSync} from 'node:fs';
import path from 'node:path';
import {describe, expect, it} from 'vitest';

const REPO_ROOT = path.resolve(__dirname, '..', '..', '..');

describe('Documentation SSOT & drift guards', () => {
    it('keeps v2-api-contract.md aligned with ADR-0041 Runs API and zero retired endpoints', () => {
        const contract = readFileSync(path.join(REPO_ROOT, 'docs', 'v2-api-contract.md'), 'utf8');
        const retired = [
            '/api/v1/chat/stream',
            '/api/v1/chat/approval',
            '/api/protected/automation-results',
            '/api/protect/image-generation',
        ];
        for (const marker of retired) {
            expect(contract).not.toContain(marker);
        }
        expect(contract).toContain('/api/v1/chat/runs');
        expect(contract).toContain('/api/v1/admin/automation-results');
        expect(contract).toContain('/api/v1/admin/automation-actions');
        expect(contract).toContain('/api/v1/me/chat-preferences');
        expect(contract).toContain('/api/v1/admin/image-generation');
        expect(contract).toContain('docs/route-inventory.txt');

        const agentWiki = readFileSync(path.join(REPO_ROOT, 'docs', 'wiki', 'Agent-Integration.md'), 'utf8');
        expect(agentWiki).not.toContain('/api/v1/chat/{stream,approval}');
        expect(agentWiki).not.toContain('/api/protected/automation-results');
    });

    it('declares explicit cross-repo SSOT ownership in AGENTS.md and docs/README.md', () => {
        const agents = readFileSync(path.join(REPO_ROOT, 'AGENTS.md'), 'utf8');
        const docsReadme = readFileSync(path.join(REPO_ROOT, 'docs', 'README.md'), 'utf8');
        expect(agents).toContain('SSOT');
        expect(docsReadme).toContain('SSOT');
        expect(docsReadme).toContain('route-inventory.txt');
        const plan = readFileSync(path.join(REPO_ROOT, 'docs', 'v2-backend-plan.md'), 'utf8');
        expect(plan).not.toContain('/blob/v2/');
    });
});
