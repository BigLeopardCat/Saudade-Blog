import { Alert, Button, Form, Input, Modal, Switch, Table, message } from 'antd'
import type { ColumnsType } from 'antd/es/table'
import { useEffect, useMemo, useRef, useState } from 'react'
import { useOptionalQueryParam } from '../../../utils/useOptionalQueryParam'
import { useDispatch } from 'react-redux'
import type { AppDispatch } from '../../../store'
import { createAnnouncement, updateAnnouncement, deleteAnnouncement, pinAnnouncement } from '../../../apis/AnnouncementMethods.tsx'
import { adminApi, useAdminAnnouncementsQuery, type AdminAnnouncementRow } from '../../../apis/adminApi'
import { notifyAnnouncementPublished } from '../../../components/AnnouncementModal/pending.ts'
import { runAdminMutation } from '../../../utils/adminMutation'

const { TextArea } = Input

const AnnouncementPage = () => {
    const dispatch = useDispatch<AppDispatch>()
    const { data = [], isFetching, isError, refetch } = useAdminAnnouncementsQuery(undefined, {
        refetchOnMountOrArgChange: true,
    })
    const urlQuery = useOptionalQueryParam('q')
    const [keyword, setKeyword] = useState(urlQuery)
    useEffect(() => {
        if (urlQuery) setKeyword(urlQuery)
    }, [urlQuery])
    const filteredData = useMemo(() => {
        const q = keyword.trim().toLowerCase()
        if (!q) return data
        return data.filter((row) =>
            `${row.id} ${row.title} ${row.content}`.toLowerCase().includes(q),
        )
    }, [data, keyword])
    const [modalOpen, setModalOpen] = useState(false)
    const [editItem, setEditItem] = useState<AdminAnnouncementRow | null>(null)
    const [form] = Form.useForm()
    const [selectedRowKeys, setSelectedRowKeys] = useState<React.Key[]>([])
    const mutationLock = useRef(false)
    const [busy, setBusy] = useState(false)

    const refresh = () => {
        dispatch(adminApi.util.invalidateTags(['AdminAnnouncements']))
    }

    const openCreate = () => { setEditItem(null); form.resetFields(); setModalOpen(true) }
    const openEdit = (record: AdminAnnouncementRow) => { setEditItem(record); form.setFieldsValue(record); setModalOpen(true) }

    const handleOk = () => runAdminMutation(mutationLock, setBusy, async () => {
        const values = await form.validateFields()
        return editItem
            ? updateAnnouncement(editItem.id, values)
            : createAnnouncement(values)
    }, () => {
        setModalOpen(false)
        message.success(editItem ? '已更新' : '已创建')
        notifyAnnouncementPublished()
        refresh()
    }, (reason) => { message.error(reason) })

    const handleDelete = () => {
        if (selectedRowKeys.length === 0) { message.warning('请选择'); return }
        return runAdminMutation(mutationLock, setBusy,
            () => deleteAnnouncement(selectedRowKeys as number[]), () => {
                setSelectedRowKeys([])
                message.success('已删除')
                notifyAnnouncementPublished()
                refresh()
            }, (reason) => { message.error(reason) })
    }

    const setPinned = (row: AdminAnnouncementRow, pinned: boolean) => runAdminMutation(mutationLock, setBusy,
        () => pinAnnouncement(row.id, pinned), () => {
            message.success(pinned ? '公告已置顶' : '已取消公告置顶')
            notifyAnnouncementPublished()
            refresh()
        }, reason => {message.error(reason)})

    const columns: ColumnsType<AdminAnnouncementRow> = [
        { title: 'ID', dataIndex: 'id', width: 60, responsive: ['lg'] },
        { title: '标题', dataIndex: 'title' },
        {title: '置顶', width: 72, render: (_: unknown, record: AdminAnnouncementRow) => <Switch checked={!!record.pinned} disabled={busy}
            aria-label={`${record.pinned ? '取消置顶' : '置顶'}公告：${record.title}`} onChange={value => {void setPinned(record, value)}}/>},
        { title: '内容', dataIndex: 'content', ellipsis: true },
        { title: '时间', dataIndex: 'createdAt', width: 180, responsive: ['lg'] },
        {
            title: '操作', width: 100,
            render: (_: unknown, record: AdminAnnouncementRow) => <a onClick={() => { if (!mutationLock.current) openEdit(record) }}>编辑</a>
        }
    ]

    return (
        <div style={{ padding: 24 }}>
            <div style={{ marginBottom: 16, display: 'flex', gap: 12, flexWrap: 'wrap', alignItems: 'center' }}>
                <Button type="primary" disabled={busy} onClick={openCreate}>新增公告</Button>
                <Button danger disabled={busy} onClick={handleDelete}>删除选中</Button>
                <Input.Search
                    allowClear
                    placeholder="搜索公告标题或内容…"
                    value={keyword}
                    onChange={(e) => setKeyword(e.target.value)}
                    style={{ width: 260, marginLeft: 'auto' }}
                />
            </div>
            {isError && (
                <Alert
                    type="error"
                    showIcon
                    style={{ marginBottom: 12 }}
                    message="公告加载失败，请重试"
                    action={<Button size="small" onClick={() => { void refetch() }}>重试</Button>}
                />
            )}
            <Table
                rowSelection={{ selectedRowKeys, onChange: setSelectedRowKeys, getCheckboxProps: () => ({ disabled: busy }) }}
                columns={columns}
                dataSource={filteredData}
                loading={isFetching && data.length === 0}
                pagination={false}
            />
            <Modal
                title={editItem ? '编辑公告' : '新增公告'}
                open={modalOpen}
                onOk={handleOk}
                onCancel={() => { if (!mutationLock.current) setModalOpen(false) }}
                confirmLoading={busy}
                cancelButtonProps={{ disabled: busy }}
                okText="保存"
                cancelText="取消"
            >
                <Form form={form} layout="vertical">
                    <Form.Item name="title" label="标题" rules={[{ required: true, message: '请输入标题' }]}>
                        <Input />
                    </Form.Item>
                    <Form.Item name="content" label="内容" rules={[{ required: true, message: '请输入内容' }]}>
                        <TextArea rows={4} />
                    </Form.Item>
                </Form>
            </Modal>
        </div>
    )
}

export default AnnouncementPage
