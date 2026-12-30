import {Button, Input, message, Tabs} from 'antd';
import type { TabsProps } from 'antd';
import { ArrowLeftOutlined } from '@ant-design/icons';
import "./index.sass"
import React, {useEffect, useState} from "react";
import { useDispatch } from "react-redux";
import type { AppDispatch } from "../../../store";
import { webInfo } from "../../../interface/Setting";
import { v1Request } from "../../../apis/v1Adapter";
import { adminApi, useWebSettingsQuery } from "../../../apis/adminApi";
import {useLocation, useNavigate} from "react-router-dom";
import { resetPublicProfileCache } from "../../../store/components/user";
import R2Storage from "./R2Storage";

/** 站点身份、社交链接和图库存储的配置入口。 */
const EMPTY: webInfo = {
    blogTitle: '',
    siteTitle: '',
    blogDescription: '',
    blogAuthor: '',
    blogIcp: '',
    blogPublicIcp: '',
    blogCopyright: '',
    userTalk: '',
    socialGithub: '',
    socialBilibili: '',
    socialEmail: '',
    socialQQ: '',
};

import { useOptionalQueryParam } from '../../../utils/useOptionalQueryParam'

const UserControl = () => {
    const navigate = useNavigate()
    const dispatch = useDispatch<AppDispatch>()
    const stateTab = (useLocation().state as { tab?: string } | null)?.tab
    const queryTab = useOptionalQueryParam('tab')
    const resolvedTab = queryTab || stateTab || '1'
    const [activeTab, setActiveTab] = useState(resolvedTab)
    useEffect(() => {
        if (queryTab) setActiveTab(queryTab)
        else if (stateTab) setActiveTab(stateTab)
    }, [queryTab, stateTab])
    const { data: settingsData } = useWebSettingsQuery()
    const [webInfo, setWebInfo] = useState<webInfo>(EMPTY);

    useEffect(() => {
        if (!settingsData) return
        const pick = (k: keyof webInfo) => (typeof settingsData[k] === 'string' ? (settingsData[k] as string) : '')
        setWebInfo({
            blogTitle: pick('blogTitle'),
            siteTitle: pick('siteTitle'),
            blogDescription: pick('blogDescription'),
            blogAuthor: pick('blogAuthor'),
            blogIcp: pick('blogIcp'),
            blogPublicIcp: pick('blogPublicIcp'),
            blogCopyright: pick('blogCopyright'),
            userTalk: pick('userTalk'),
            socialGithub: pick('socialGithub'),
            socialBilibili: pick('socialBilibili'),
            socialEmail: pick('socialEmail'),
            socialQQ: pick('socialQQ'),
        })
    }, [settingsData]);

    const comeBack = () => {
        navigate(-1)
    }

    const handleChange = (event: { target: { id: string; value: string; }; }) => {
        const { id, value } = event.target;
        setWebInfo({ ...webInfo, [id]: value });
    };

    const handleSubmit: React.FormEventHandler<HTMLFormElement> | undefined = (e: { preventDefault: () => void; }) => {
        e.preventDefault();
        v1Request({
            url: '/api/v1/admin/settings',
            method: 'PATCH',
            data: webInfo
        }).then((res) => {
            if(res.status === 200 && res.data?.code === 200){
                resetPublicProfileCache()
                dispatch(adminApi.util.invalidateTags(['WebSettings']))
                message.success("保存成功")
            } else {
                message.error(res.data?.message || "保存失败")
            }
        })
    }

    /** 每个输入框的属性基本一样，抽一处——两页签十几个字段，各写一遍必然漂移。
     *  `hint` 给"这一项在链路上不是唯一来源"的字段用（目前只有博客作者）：把优先级
     *  写在字段下面，免得改完没生效时以为是 bug——**字段还在、只是被更靠前的来源盖住**，
     *  这正是本仓最恨的那种"看起来是死配置"的坑。 */
    const field = (id: keyof webInfo, label: string, extra?: { multiline?: boolean; hint?: string }) => (
        <div key={id} className='uc-70' style={{ width: '70%', marginBottom: 18 }}>
            <label htmlFor={id} style={{ display: 'block', marginBottom: 6, fontSize: 13, opacity: 0.8 }}>
                {label}
            </label>
            {extra?.multiline ? (
                <Input.TextArea
                    id={id}
                    rows={3}
                    size="large"
                    onChange={handleChange}
                    value={webInfo[id] == null ? '' : String(webInfo[id])}
                />
            ) : (
                <Input
                    id={id}
                    size="large"
                    onChange={handleChange}
                    value={webInfo[id] == null ? '' : String(webInfo[id])}
                />
            )}
            {extra?.hint && (
                <div style={{ marginTop: 4, fontSize: 12, opacity: 0.65 }}>{extra.hint}</div>
            )}
        </div>
    )

    const items: TabsProps['items'] = [
        {
            key: '1',
            label: <h3>站点信息</h3>,
            children: <>
                <form className='web_setting' onSubmit={handleSubmit}>
                    {field('blogTitle', '博客标题', { hint: '显示在顶部导航栏左侧（与右侧 Blog 拼接展示）' })}
                    {field('siteTitle', '站点全称（SEO 标题）', { hint: '实时同步到网页标题、Open Graph、RSS 与 llms.txt，保存即生效' })}
                    {field('blogDescription', '站点简介（SEO 描述）', { multiline: true, hint: '实时同步到搜索结果摘要、Open Graph、RSS 与 llms.txt，保存即生效，无需重新构建' })}
                    {field('blogAuthor', '博客作者', { hint: '署名优先取个人中心的昵称；昵称为空时才用这里' })}
                    {field('userTalk', '个性签名')}
                    {field('blogIcp', 'ICP 备案号')}
                    {field('blogPublicIcp', '公安网安备案号')}
                    {field('blogCopyright', '版权署名')}
                    <div className='uc-70' style={{ justifyContent: 'flex-end', display: 'flex', width: '70%' }}>
                        <Button type="primary" htmlType="submit" style={{ width: 100 }}>保存</Button>
                    </div>
                </form>
            </>,
        },
        {
            key: '2',
            label: <h3>社交媒体</h3>,
            children: <>
                <form className='web_setting' onSubmit={handleSubmit}>
                    {field('socialGithub', 'Github')}
                    {field('socialBilibili', 'Bilibili')}
                    {field('socialEmail', 'Email')}
                    {field('socialQQ', 'QQ')}
                    <div className='uc-70' style={{ justifyContent: 'flex-end', display: 'flex', width: '70%' }}>
                        <Button type="primary" htmlType="submit" style={{ width: 100 }}>保存</Button>
                    </div>
                </form>
            </>,
        },
        {
            key: '4',
            label: <h3>图库存储</h3>,
            // 同样不属于 webInfo 那套表单：它只提交 R2 那五个键（见 R2Storage 头注）。
            // 图库页那颗「R2 存储 · N%」按钮会带着 `{tab:'4'}` 跳到这里。
            children: <R2Storage />,
        },
    ];

    return (
        <div className='allin'>
            <Button
                shape="circle"
                icon={<ArrowLeftOutlined />}
                aria-label="返回"
                style={{ position: 'absolute', cursor: 'pointer' }}
                onClick={comeBack}
            />
            <Tabs activeKey={activeTab} onChange={setActiveTab} items={items} centered={true} />
        </div>
    );
}

export default UserControl;
