import { createRoot } from 'react-dom/client'
import { useState } from 'react'
import { Provider } from 'react-redux'
import { ConfigProvider } from 'antd'
import zhCN from 'antd/locale/zh_CN'
import store from '../../../src/store'
import Announcement from '../../../src/pages/Dashboard/Announcement'

export function AnnouncementHarness() {
  const [mounted, setMounted] = useState(true)
  return <Provider store={store}><ConfigProvider locale={zhCN} theme={{ token: { fontFamily: '"Noto Sans CJK SC", sans-serif' } }}>
    <button onClick={() => setMounted(value => !value)}>切换挂载</button>
    {mounted && <Announcement />}
  </ConfigProvider></Provider>
}
createRoot(document.getElementById('root')!).render(<AnnouncementHarness />)
