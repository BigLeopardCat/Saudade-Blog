import {useEffect, useRef, useState} from 'react';
import {
    useSupportReadQuery,
    useSupportWriteMutation,
    type Action,
    type CaseKind,
    type Detail,
    type Entry,
    type Page,
    type Status,
    type SupportApiError,
    type Ticket,
    type Topic,
} from '../../apis/supportApi';
import {getUidFromToken} from '../../utils/auth';

export type {Action, CaseKind, Detail, Entry, Page, Status, Ticket, Topic};

export function useRead<T>(path: string, token: string | null, revision: number, pollMs = 0) {
    const ownerUserId = token ? getUidFromToken(token) : null;
    const query = useSupportReadQuery(
        {path, ownerUserId},
        {
            pollingInterval: pollMs > 0 ? pollMs : 0,
            skipPollingIfUnfocused: true,
        },
    );
    const prevRevision = useRef(revision);
    useEffect(() => {
        if (prevRevision.current !== revision) {
            prevRevision.current = revision;
            void query.refetch();
        }
    }, [revision, query]);
    if (query.isFetching && query.data === undefined && query.error === undefined) {
        return undefined;
    }
    if (query.error) {
        const err = query.error as SupportApiError;
        return {path, revision, error: err?.message || '客服服务暂时不可用'};
    }
    if (query.data !== undefined) {
        return {path, revision, data: query.data as T};
    }
    return undefined;
}

// Reusing an uncertain request allows a lost response to be reconciled by the server.
export function useWrite(token: string) {
    const [trigger] = useSupportWriteMutation();
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState('');
    const pending = useRef(false);
    const last = useRef<{intent: string; key: string} | null>(null);

    async function send(
        path: string,
        body: Record<string, unknown>,
        onConflict?: () => void,
    ): Promise<Ticket | undefined> {
        if (pending.current) return;
        const intent = JSON.stringify([path, body]);
        if (last.current?.intent !== intent) last.current = {intent, key: crypto.randomUUID()};
        pending.current = true;
        setBusy(true);
        setError('');
        try {
            const record = await trigger({
                path,
                token,
                body: {...body, requestId: last.current.key},
            }).unwrap();
            last.current = null;
            return record;
        } catch (e) {
            const err = e as SupportApiError | Error;
            setError(err?.message || '客服服务暂时不可用');
            if ('status' in err && err.status === 409) onConflict?.();
        } finally {
            pending.current = false;
            setBusy(false);
        }
    }
    return {busy, error, send};
}
