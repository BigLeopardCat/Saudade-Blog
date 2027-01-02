import {useCallback, useEffect} from 'react'
import {privateApi, UNREAD_CHANGED_EVENT} from '../../apis/privateApi'
import type {UnreadSummary} from '../../interface/ProfileType'
import {getUidFromToken} from '../../utils/auth'
import {useAuthToken} from '../../utils/useAuthToken'
export {UNREAD_CHANGED_EVENT} from '../../apis/privateApi'

const EMPTY: UnreadSummary = {notifications: 0, messages: 0, total: 0,
    pendingReview: 0, pendingQuota: 0, pendingComments: 0}

export function notifyUnreadChanged(): void {
    window.dispatchEvent(new Event(UNREAD_CHANGED_EVENT))
}

export function useUnread(enabled: boolean) {
    const owner = getUidFromToken(useAuthToken())
    const active = enabled && owner !== null
    const query = privateApi.useUnreadQuery(owner ?? 0, {
        skip: !active,
        pollingInterval: 15_000,
        skipPollingIfUnfocused: true,
        refetchOnMountOrArgChange: true,
    })
    const { isUninitialized, refetch, currentData } = query
    const refresh = useCallback(() => {
        if (!isUninitialized) void refetch()
    }, [isUninitialized, refetch])

    useEffect(() => {
        if (!active) return
        const onVisible = () => {
            if (document.visibilityState === 'visible') refresh()
        }
        window.addEventListener('focus', refresh)
        document.addEventListener('visibilitychange', onVisible)
        return () => {
            window.removeEventListener('focus', refresh)
            document.removeEventListener('visibilitychange', onVisible)
        }
    }, [active, refresh])

    return {
        counts: active ? currentData ?? EMPTY : EMPTY,
        refresh,
    }
}
