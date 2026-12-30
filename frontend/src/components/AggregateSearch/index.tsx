import {t as tr, useLocale} from '../../i18n';
import { lazy, Suspense, useCallback, useEffect, useRef, useState } from 'react';
import { Button, Card, Space } from 'antd';
import { CloseOutlined, HistoryOutlined } from '@ant-design/icons';
import { useAggregateSearchQueryState, useLazyAggregateSearchQuery } from '../../apis/SearchMethods';
import { allHits, hitsOf, TYPE_LABEL, TYPE_ORDER } from '../../frontHome/Head/aggregate';
import type { AggregateTarget, SearchType } from '../../frontHome/Head/aggregate';
import { highlightParts } from './highlight';
import './index.scss';
import LanguageSwitcher from '../LanguageSwitcher';
// Keep visualization dormant until graph construction is reliable; content search stays available.
const ARTICLE_GRAPH_ENABLED = false;
const ArticleGraph = ARTICLE_GRAPH_ENABLED ? lazy(() => import('../ArticleGraph')) : null;
const RECENT_KEY = 'saudade_recent_searches';
const MAX_RECENT = 6;

function readRecentSearches(): string[] {
    try {
        const raw = localStorage.getItem(RECENT_KEY);
        if (!raw) return [];
        const parsed = JSON.parse(raw);
        if (!Array.isArray(parsed)) return [];
        return parsed.filter((s): s is string => typeof s === 'string' && !!s.trim()).slice(0, MAX_RECENT);
    } catch {
        return [];
    }
}

function saveRecentSearch(q: string): string[] {
    const cleaned = q.trim();
    if (!cleaned) return readRecentSearches();
    const next = [cleaned, ...readRecentSearches().filter(item => item !== cleaned)].slice(0, MAX_RECENT);
    try {
        localStorage.setItem(RECENT_KEY, JSON.stringify(next));
    } catch { /* ignore */ }
    return next;
}

export default function AggregateSearch({ onOpen }: { onOpen: (hit: AggregateTarget) => void }) {
    useLocale();
    const openGraphArticle = useCallback((id: number) => onOpen({type: 'note', key: id, noteId: null}), [onOpen]);
    const [keyword, setKeyword] = useState('');
    const [recent, setRecent] = useState<string[]>(() => readRecentSearches());
    const [mode, setMode] = useState<'content' | 'graph'>('content');
    const [type, setType] = useState<SearchType | 'all'>('all');
    const [page, setPage] = useState(1);
    const [activeIndex, setActiveIndex] = useState(0);
    const [composing, setComposing] = useState(false);
    const [trigger] = useLazyAggregateSearchQuery();
    const inputRef = useRef<HTMLInputElement>(null);
    const lastQuery = useRef('');
    const request = useRef<ReturnType<typeof trigger> | null>(null);
    const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
    const query = keyword.trim();
    const args = { keyword: query, page, pageSize: 20, ...(type !== 'all' ? { type } : {}) };
    const selectedState = useAggregateSearchQueryState(args, { skip: !query || mode !== 'content' });
    const overview = useAggregateSearchQueryState({ keyword: query, page: 1, pageSize: 20 }, { skip: !query || mode !== 'content' });
    const data = selectedState.currentData;
    const preview = page === 1 ? overview.currentData : undefined;
    const info = data || preview;
    const pending = !!query && (composing || selectedState.isFetching || (!data && !selectedState.isError));
    const rows = data ? (type === 'all' ? allHits(data) : hitsOf(data, type)) :
        preview && type !== 'all' ? hitsOf(preview, type) : [];
    const selected = Math.min(activeIndex, rows.length - 1);
    const marks = info?.terms || query.split(/\s+/);
    const highlight = (text: string) => highlightParts(text, marks).map((part, index) => part.match ? <mark key={index}>{part.text}</mark> : part.text);

    useEffect(() => {
        if (!query || composing || mode !== 'content') return;
        timer.current = setTimeout(() => {
            timer.current = null;
            lastQuery.current = query;
            request.current = trigger({ keyword: query, page, pageSize: 20, ...(type !== 'all' ? { type } : {}) }, true);
        }, lastQuery.current === query ? 0 : 300);
        return () => {
            if (timer.current !== null) clearTimeout(timer.current);
            timer.current = null;
            request.current?.abort();
        };
    }, [query, page, type, composing, trigger, mode]);
    useEffect(() => {
        (mode === 'content' ? document.getElementById(`aggregate-hit-${selected}`) : null)?.scrollIntoView?.({ block: 'nearest' });
    }, [selected, mode]);
    const openAndRemember = (hit: AggregateTarget) => {
        if (query) setRecent(saveRecentSearch(query));
        onOpen(hit);
    };
    const removeRecent = (term: string) => {
        const next = recent.filter(item => item !== term);
        setRecent(next);
        try {
            localStorage.setItem(RECENT_KEY, JSON.stringify(next));
        } catch { /* ignore */ }
    };
    const clearAllRecent = () => {
        setRecent([]);
        try {
            localStorage.removeItem(RECENT_KEY);
        } catch { /* ignore */ }
    };
    const submit = () => {
        if (!query || composing || mode !== 'content') return;
        if (timer.current !== null) clearTimeout(timer.current);
        timer.current = null;
        request.current?.abort();
        lastQuery.current = query;
        setRecent(saveRecentSearch(query));
        request.current = trigger(args, true);
    };
    const changeType = (next: SearchType | 'all') => {
        setType(next);
        setPage(1); setActiveIndex(0);
    };
    const error = selectedState.isError && !pending ? selectedState.error : undefined;
    const errorMessage = error && 'message' in error ? error.message : '搜索失败，请稍后重试';
    return <section className="aggregateSearch" aria-label={tr("站内聚合搜索")}>
        <div className="aggregateSearchInput">
            <LanguageSwitcher />
            <input ref={inputRef} autoFocus type="text" inputMode="search" role="combobox" aria-label={tr("搜索站内内容")}
                aria-autocomplete="list" aria-expanded={mode === 'content' && rows.length > 0} aria-controls="aggregate-search-results"
                aria-activedescendant={mode === 'content' && rows.length ? `aggregate-hit-${selected}` : undefined}
                className="searchModalInput" placeholder={mode === 'graph' ? tr("描述问题，探索相关文章图谱") : tr("搜索文章、说说、留言和评论")} maxLength={mode === 'graph' ? 64 : 128} value={keyword}
                onChange={event => { setKeyword(event.target.value); setPage(1); setType('all'); setActiveIndex(0); }}
                onCompositionStart={() => setComposing(true)} onCompositionEnd={() => setComposing(false)}
                onKeyDown={event => {
                    if (event.nativeEvent.isComposing || composing) return;
                    if (mode === 'graph') { if (event.key === 'Enter') event.preventDefault(); return; }
                    if (event.key === 'ArrowDown' && rows.length) { event.preventDefault(); setActiveIndex((selected + 1) % rows.length); }
                    if (event.key === 'ArrowUp' && rows.length) { event.preventDefault(); setActiveIndex((selected + rows.length - 1) % rows.length); }
                    if (event.key === 'Enter') { event.preventDefault(); if (rows[selected]) openAndRemember(rows[selected]); else submit(); }
                }} />
            {keyword && <button type="button" className="searchClear" aria-label={tr("清空搜索")}
                onClick={() => { setKeyword(''); setPage(1); setType('all'); setActiveIndex(0); inputRef.current?.focus(); }}><CloseOutlined /></button>}
            {ARTICLE_GRAPH_ENABLED && <button type="button" className="searchMode" aria-label={tr("文章向量图谱检索")} aria-pressed={mode === 'graph'}
                onClick={() => { setMode(value => value === 'content' ? 'graph' : 'content'); setActiveIndex(0); }}>
                {mode === 'graph' ? tr("内容搜索") : tr("文章图谱")}
            </button>}
        </div>
        {ArticleGraph && mode === 'graph' && <Suspense fallback={<p role="status">{tr("正在加载文章图谱…")}</p>}>
            <ArticleGraph query={query} composing={composing} onOpenArticle={openGraphArticle} />
        </Suspense>}
        {mode === 'content' && !query && (
            <div className="aggregateSearchEmptyState">
                {recent.length > 0 && (
                    <div className="searchRecentBlock">
                        <div className="searchRecentHeader">
                            <span><HistoryOutlined /> {tr("最近搜索")}</span>
                            <button type="button" className="searchRecentClear" onClick={clearAllRecent}>{tr("清空记录")}</button>
                        </div>
                        <div className="searchRecentList">
                            {recent.map(term => (
                                <span key={term} className="searchRecentPill">
                                    <button type="button" className="searchRecentTerm" onClick={() => { setKeyword(term); setPage(1); setType('all'); setActiveIndex(0); inputRef.current?.focus(); }}>
                                        {term}
                                    </button>
                                    <button type="button" className="searchRecentDel" aria-label={tr("移除最近搜索")} onClick={() => removeRecent(term)}>
                                        ×
                                    </button>
                                </span>
                            ))}
                        </div>
                    </div>
                )}
                <div className="searchShortcutHints">
                    <span><kbd>↑</kbd><kbd>↓</kbd> {tr("选择")}</span>
                    <span><kbd>Enter</kbd> {tr("打开")}</span>
                    <span><kbd>Esc</kbd> {tr("关闭")}</span>
                    <span><kbd>Ctrl</kbd>+<kbd>K</kbd> {tr("随时唤起")}</span>
                </div>
            </div>
        )}
        {mode === 'content' && query && <Card variant="borderless" className="aggregateSearchCard" title={<div className="searchTitleRow">
            <span className="searchTotal">{tr("搜索结果")}{info ? `（${info.total}）` : ''}</span>
            <span className="searchChips"><button type="button" className={`search-chip${type === 'all' ? ' is-active' : ''}`}
                aria-pressed={type === 'all'} onClick={() => changeType('all')}>{tr("全部")}</button>{TYPE_ORDER.map(kind => <button key={kind} type="button"
                className={`search-chip${type === kind ? ' is-active' : ''}`} aria-pressed={type === kind}
                onClick={() => changeType(kind)}>{tr(TYPE_LABEL[kind])}（{info?.counts?.[kind] ?? '…'}）</button>)}</span>
        </div>}>
            <div className="searchStatus">{pending && <p role="status" className="searchBusy">{tr("正在读取结果…")}</p>}</div>
            {error && <div role="alert" className="searchEmpty">{tr(String(errorMessage))}<Button onClick={submit}>{tr("重试")}</Button></div>}
            <div id="aggregate-search-results" role="listbox" aria-label={tr("搜索结果")} aria-busy={pending} className="search-results-list">
                {rows.map((hit, index) => <button key={`${hit.type}-${hit.key}`} type="button" role="option"
                    tabIndex={-1} id={`aggregate-hit-${index}`} aria-selected={index === selected}
                    onMouseEnter={() => setActiveIndex(index)} onClick={() => openAndRemember(hit)} className="search-item">
                    <span className={`search-badge search-badge-${hit.type}`}>{tr(TYPE_LABEL[hit.type])}</span>
                    <span className="search-item-main">
                        {hit.title && <span className="search-item-title">{highlight(hit.title)}</span>}
                        <span className="search-item-snippet">{highlight(hit.snippet)}</span>
                        <span className="search-item-meta">{[hit.author, hit.createTime].filter(Boolean).join(' · ')}</span>
                    </span>
                </button>)}
            </div>
            {data && rows.length === 0 && <p className="searchEmpty">{data.total === 0 ? tr("未找到相关内容") : type !== 'all' ? tr("「{0}」里没有命中的内容", {"0": tr(TYPE_LABEL[type])}) : tr("本页没有更多结果")}</p>}
            {data && <Space className="searchPagination" wrap>
                <span>{tr("第 {page} 页，本页 {count} 条，共 {total} 条", {page, count: rows.length, total: type === 'all' ? data.total : data.counts[type]})}</span>
                <Button disabled={page <= 1} onClick={() => { setPage(value => value - 1); setActiveIndex(0); }}>{tr("上一页")}</Button>
                <Button disabled={!data.hasMore || page >= 100} onClick={() => { setPage(value => value + 1); setActiveIndex(0); }}>{tr("下一页")}</Button>
            </Space>}
        </Card>}
    </section>;
}
