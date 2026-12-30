import './index.sass'
import {Avatar, Card, ConfigProvider, Empty, Form, Input, message, Modal, Popconfirm} from "antd";
import { EditOutlined,DeleteOutlined  } from '@ant-design/icons';
import NewButton from "../../../components/Buttons/NewButton";
import SearchButton from "../../../components/Buttons/SearchButton";
import {useEffect, useMemo, useState} from "react";
import {useOptionalQueryParam} from "../../../utils/useOptionalQueryParam";
import {useDispatch} from "react-redux";
import type {AppDispatch} from "../../../store";
import {Talk, updateTalk} from "../../../interface/TalkType";
import dayjs from "dayjs";
import {createTalk, delTalkById, updateTalkById} from "../../../apis/TalkMethods.tsx";
import {adminApi, useAdminTalksQuery} from "../../../apis/adminApi";

const Comments = () => {
    //hooks区域
    //修改弹出窗口
    const dispatch = useDispatch<AppDispatch>();
    const [form] = Form.useForm();
    const [open, setOpen] = useState(false);
    const [confirmLoading, setConfirmLoading] = useState(false);
    const { data: talks = [] } = useAdminTalksQuery();
    const [isEdit,setEdit] = useState(0)
    const urlQuery = useOptionalQueryParam('q')
    const [keyword, setKeyword] = useState(urlQuery)
    useEffect(() => {
        if (urlQuery) setKeyword(urlQuery)
    }, [urlQuery])

    const refreshTalks = () => {
        dispatch(adminApi.util.invalidateTags(['AdminTalks']));
    };

    const showModal = () => {
        setOpen(true);
    };

    const change_comment = (value: Talk) => {
        // Must clear form first to avoid artifacts or stale data race
        form.resetFields(); 
        setEdit(value.talkKey);
        setOpen(true); // Don't use showModal here to be explicit
        
        // Timeout to ensure modal is rendered and form instance is ready
        setTimeout(() => {
            form.setFieldsValue({
                talkTitle: value.talkTitle,
                content: value.content,
            });
        }, 100);
    }

    const handleOk = async () => {
        try {
            await form.validateFields();
            setConfirmLoading(true);
            
            const formValues = form.getFieldsValue();
            const nowTime = dayjs(new Date()).format("YYYY-MM-DD HH:mm:ss");

            if (isEdit !== 0) {
                // Update Logic
                const data: updateTalk = {
                    talkTitle: formValues.talkTitle,
                    content: formValues.content,
                    updateTime: nowTime
                }
                
                const res = await updateTalkById(data, isEdit);
                if (res.status == 200) {
                    refreshTalks();
                    message.success("更新成功");
                } else {
                    message.error("更新失败");
                }
            } else {
                // Create Logic
                const data: Talk = {
                    ...formValues,
                    createTime: nowTime,
                    updateTime: nowTime
                }
                const res = await createTalk(data);
                if (res.status === 200) {
                    refreshTalks();
                    message.success("发布成功");
                } else {
                   message.error("发布失败");
                }
            }
        } catch (error) {
           console.error("Validation failed:", error);
        } finally {
            setConfirmLoading(false);
            setEdit(0);
            form.resetFields();
            setOpen(false);
        }
    };

    const handleCancel = () => {
        setEdit(0)
        form.resetFields()
        setOpen(false);
    };

    //确认逻辑
    const confirm = async (id: number) => {
        try {
            const res = await delTalkById(id);
            if (res.status === 200) {
                refreshTalks();
                message.success("删除成功");
            } else {
                await message.error("删除失败");
            }
        } catch (err) {
            console.log(err);
            await message.error("删除失败");
        }
    }

    //表单提交
    const onFinish = async () => {
        // Just proxy to handleOk to keep logic unified
        handleOk();
    };

    //弹窗表单
    const formItemLayout = {
        labelCol: {
            xs: { span: 24 },
            sm: { span: 6 },
        },
        wrapperCol: {
            xs: { span: 24 },
            sm: { span: 14 },
        },
    };



    const filteredTalks = useMemo(() => {
        const q = keyword.trim().toLowerCase();
        if (!q) return talks;
        return talks.filter((talk) =>
            `${talk.talkTitle || ''} ${talk.content || ''} ${talk.nickname || ''}`.toLowerCase().includes(q)
        );
    }, [talks, keyword]);

    return <div className='Comments_Body'>
        <ConfigProvider
            theme={{
                components: {
                    Card: {
                    },
                },
            }}
        >
            <div className="action">
                <NewButton onClick={showModal}/>
                <div style={{ display: "flex", flexDirection: 'row', alignItems: 'center' }}>
                    <h2 style={{ margin: 0, display: 'flex', alignItems: 'center', gap: 8 }}>
                        <i className="iconfont icon-pinglun4" style={{ fontWeight: '100', fontSize: 34, color: 'var(--washi-sky, #8fd3ea)' }} /> 说说
                    </h2>
                </div>
                <SearchButton value={keyword} onChange={setKeyword} />
            </div>
            {filteredTalks.length === 0 ? (
                <Empty description={keyword.trim() ? '没有匹配的说说' : '还没有说说'} style={{ marginTop: 48 }} />
            ) : (
                <div className="talkGrid">
                    {filteredTalks.map((talk: Talk) => (
                        <div key={talk.talkKey} className="talkGridItem">
                            <Card
                                hoverable
                                className='talkCard'
                                actions={[
                                    <EditOutlined key="edit" onClick={()=>change_comment(talk)}/>,
                                    <Popconfirm
                                        key="delete"
                                        title="删除确认"
                                        description="确定删除此说说?"
                                        onConfirm={()=>confirm(talk.talkKey)}
                                        okText="Yes"
                                        cancelText="No"
                                    >
                                        <DeleteOutlined />
                                    </Popconfirm>
                                ]}
                            >
                                <Card.Meta
                                    avatar={<Avatar src={talk.avatar || undefined} />}
                                    title={talk.talkTitle || '无标题说说'}
                                    description={talk.content}
                                />
                                <div className='talkCard__footer'>
                                    <span className='talkCard__time'>
                                        {talk.createTime ? dayjs(talk.createTime).format('YYYY-MM-DD HH:mm') : ''}
                                    </span>
                                    <span className='talkCard__who'>{talk.nickname}</span>
                                </div>
                            </Card>
                        </div>
                    ))}
                </div>
            )}

            <Modal
                title="说说修改"
                open={open}
                onOk={handleOk}
                confirmLoading={confirmLoading}
                onCancel={handleCancel}
                okText={isEdit===0? '发布' : '保存'}
                cancelText='取消'
            >
                <Form {...formItemLayout} variant="filled" style={{ maxWidth: 600 }} onFinish={onFinish} form={form}>
                    <Form.Item<string> label="标题" name="talkTitle">
                        <Input />
                    </Form.Item>

                    <Form.Item<string>
                        label="内容"
                        name="content"
                    >
                        <Input.TextArea autoSize/>
                    </Form.Item>

                </Form>
            </Modal>
        </ConfigProvider>
    </div>
}

export default Comments
