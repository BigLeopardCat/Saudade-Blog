import {describe, expect, it} from 'vitest'
import {
    hasArticleInvalidation,
    hasCatalogMutation,
    hasFavoriteMutation,
    hasGalleryMutation,
} from '../../src/components/UserCenter/agentTurn'

describe('article invalidation hints', () => {
    it('ignores chat, read-only and prepare-only turns, and malformed IDs', () => {
        expect(hasArticleInvalidation(new Event('agent-turn-done'))).toBe(false)
        for (const detail of [undefined, {}, {confirmationAttempted: false, articleIdsToRefresh: [1]},
            {confirmationAttempted: true, articleIdsToRefresh: []},
            {confirmationAttempted: true, articleIdsToRefresh: ['1', -1, 0, 1.5, NaN]}]) {
            expect(hasArticleInvalidation(new CustomEvent('agent-turn-done', {detail}))).toBe(false)
        }
    })
    it('revalidates a confirmed attempt without treating the hint as execution proof', () => {
        expect(hasArticleInvalidation(new CustomEvent('agent-turn-done', {detail: {
            confirmationAttempted: true, articleIdsToRefresh: [42],
        }}))).toBe(true)
    })
    it('invalidates gallery, catalog and favorites caches on Tier 1 tool mutations', () => {
        const chatOnly = new CustomEvent('agent-turn-done', {detail: {confirmationAttempted: false, mutatedTools: ['admin_list']}})
        expect(hasGalleryMutation(chatOnly)).toBe(false)
        expect(hasCatalogMutation(chatOnly)).toBe(false)
        expect(hasFavoriteMutation(chatOnly)).toBe(false)

        const galleryWrite = new CustomEvent('agent-turn-done', {detail: {confirmationAttempted: false, mutatedTools: ['admin_manage_gallery']}})
        expect(hasGalleryMutation(galleryWrite)).toBe(true)
        expect(hasCatalogMutation(galleryWrite)).toBe(false)

        const favWrite = new CustomEvent('agent-turn-done', {detail: {confirmationAttempted: false, mutatedTools: ['my_favorite']}})
        expect(hasFavoriteMutation(favWrite)).toBe(true)
    })
})
