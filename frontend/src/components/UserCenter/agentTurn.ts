export const AGENT_TURN_DONE_EVENT = 'agent-turn-done'

export interface AgentTurnDetail {
    confirmationAttempted: boolean
    articleIdsToRefresh: number[]
    mutatedTools?: string[]
}

const GALLERY_MUTATION_TOOLS = new Set([
    'admin_manage_gallery',
    'admin_image_generation',
    'generate_image',
    'admin_delete_records',
])

const CATALOG_MUTATION_TOOLS = new Set([
    'admin_manage_article',
    'admin_manage_taxonomy',
    'admin_delete_records',
])

const FAVORITE_MUTATION_TOOLS = new Set([
    'my_favorite',
    'my_action',
])

function mutatedToolList(event: Event): string[] {
    const raw = (event as CustomEvent<Partial<AgentTurnDetail> | undefined>).detail?.mutatedTools
    return Array.isArray(raw) ? raw.filter((t): t is string => typeof t === 'string') : []
}

export function isConfirmationAttempt(event: Event): boolean {
    return (event as CustomEvent<Partial<AgentTurnDetail> | undefined>).detail?.confirmationAttempted === true
}

export function hasGalleryMutation(event: Event): boolean {
    return isConfirmationAttempt(event) || mutatedToolList(event).some(t => GALLERY_MUTATION_TOOLS.has(t))
}

export function hasCatalogMutation(event: Event): boolean {
    return isConfirmationAttempt(event) || mutatedToolList(event).some(t => CATALOG_MUTATION_TOOLS.has(t))
}

export function hasFavoriteMutation(event: Event): boolean {
    return isConfirmationAttempt(event) || mutatedToolList(event).some(t => FAVORITE_MUTATION_TOOLS.has(t))
}

/** Invalidation hints request a read; they never assert that a write succeeded. */
export function hasArticleInvalidation(event: Event): boolean {
    const detail = (event as CustomEvent<Partial<AgentTurnDetail> | undefined>).detail
    return detail?.confirmationAttempted === true
        && Array.isArray(detail.articleIdsToRefresh)
        && detail.articleIdsToRefresh.some(id => Number.isSafeInteger(id) && id > 0)
}
