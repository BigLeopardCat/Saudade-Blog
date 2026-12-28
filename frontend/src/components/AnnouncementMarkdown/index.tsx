import {useEffect, useMemo, useRef} from 'react'
import {enhanceChatContent, renderBlogMarkdown} from '../../utils/chatMarkdown'
import './index.sass'

interface AnnouncementMarkdownProps {
    text?: string
    className?: string
}

/**
 * Safe Markdown renderer for announcements and notice details.
 * Reuses the sanitized blog Markdown pipeline (GFM, breaks, gemoji, math, and :sticker: shortcodes).
 */
export default function AnnouncementMarkdown({text = '', className = ''}: AnnouncementMarkdownProps) {
    const ref = useRef<HTMLDivElement>(null)
    const html = useMemo(() => (text ? renderBlogMarkdown(text) : ''), [text])

    useEffect(() => {
        if (ref.current && html) {
            enhanceChatContent(ref.current)
        }
    }, [html])

    return (
        <div
            ref={ref}
            className={`announcementMarkdown${className ? ` ${className}` : ''}`}
            dangerouslySetInnerHTML={{__html: html}}
        />
    )
}
