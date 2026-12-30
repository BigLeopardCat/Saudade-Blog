import {useState} from 'react'
import {createRoot} from 'react-dom/client'
import {Provider} from 'react-redux'
import store from '../../../src/store'
import NoteEditor from '../../../src/components/Editor'
import '../../../src/pages/Dashboard/Notes/NewNotes/index.sass'

function Preview() {
  const [content, setContent] = useState('# 编辑预览\n\n正文与 **强调**。\n\n[链接](https://example.com)\n\n`const value = 1`')
  return <>
    <div className="markdown-body" data-testid="outside-preview">文章页画布</div>
    <div className="dashboardPage" style={{height: 520, display: 'flex', flexDirection: 'column', overflow: 'hidden'}}>
      <div className="notes-container">
        <div className="article-toolbar">
          <button type="button" onClick={() => setContent(Array.from({length: 80}, (_, i) => `## 第 ${i + 1} 节\n\n这是用于验证长文章编辑与预览区域滚动的第 ${i + 1} 段正文。`).join('\n\n'))}>
            填充长文
          </button>
        </div>
        <div className="new_article">
          <NoteEditor noteContent={content} setNoteContent={setContent}/>
        </div>
      </div>
    </div>
  </>
}

createRoot(document.getElementById('root')!).render(<Provider store={store}><Preview/></Provider>)
