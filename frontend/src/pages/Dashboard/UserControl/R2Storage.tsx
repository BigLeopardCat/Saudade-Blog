import { useEffect, useState } from 'react'
import { useDispatch } from 'react-redux'
import { Alert, Button, Input, InputNumber, Progress, Space, Switch, message } from 'antd'
import type { AppDispatch } from '../../../store'
import { v1Request } from '../../../apis/v1Adapter'
import { getR2Usage } from '../../../apis/ImageMethods.tsx'
import { galleryApi } from '../../../apis/galleryApi'
import { adminApi, useWebSettingsQuery } from '../../../apis/adminApi'
import type { R2Usage } from '../../../interface/Setting.d'
import { DEFAULT_QUOTA_GB, usagePercent, usageText } from '../../../utils/r2Quota'


/** 表单草稿。读的是服务端**存着的**值，不是生效值（生效值在 `/api/protect/images/r2`）。 */
interface R2Form {
    enabled: boolean;
    bucket: string;
    prefix: string;
    publicBase: string;
    quotaGB: number | null;
}

const EMPTY: R2Form = {
    enabled: false,
    bucket: '',
    prefix: '',
    publicBase: '',
    quotaGB: DEFAULT_QUOTA_GB,
};

const R2Storage = () => {
    const dispatch = useDispatch<AppDispatch>();
    const settingsQuery = useWebSettingsQuery();
    const r2Query = galleryApi.useR2UsageQuery();
    const [form, setForm] = useState<R2Form>(EMPTY);
    const [saving, setSaving] = useState(false);
    const [refreshing, setRefreshing] = useState(false);
    const usage: R2Usage | null = r2Query.data ?? null;

    useEffect(() => {
        const d = settingsQuery.data;
        if (!d) return;
        setForm({
            enabled: !!d.r2ImageEnabled,
            bucket: typeof d.r2ImageBucket === 'string' ? d.r2ImageBucket : '',
            prefix: typeof d.r2ImagePrefix === 'string' ? d.r2ImagePrefix : '',
            publicBase: typeof d.r2ImagePublicBase === 'string' ? d.r2ImagePublicBase : '',
            quotaGB: typeof d.r2ImageQuotaGB === 'number' && d.r2ImageQuotaGB > 0
                ? d.r2ImageQuotaGB
                : DEFAULT_QUOTA_GB,
        });
    }, [settingsQuery.data]);

    const loadUsage = async (opts?: { silent?: boolean; refresh?: boolean }) => {
        setRefreshing(true);
        try {
            const res = await getR2Usage({ refresh: opts?.refresh });
            if (res.data?.code === 200) {
                dispatch(galleryApi.util.upsertQueryData('r2Usage', undefined, res.data.data as R2Usage));
            } else if (!opts?.silent) {
                message.error(res.data?.message || '读取 R2 用量失败');
            }
        } catch {
            if (!opts?.silent) message.error('读取 R2 用量失败');
        } finally {
            setRefreshing(false);
        }
    };

    const save = async () => {
        if (form.quotaGB === null || !(form.quotaGB > 0)) {
            message.error('配额要填一个大于 0 的数字（单位 GB）');
            return;
        }
        setSaving(true);
        try {
            const res = await v1Request({
                url: '/api/v1/admin/settings',
                method: 'PATCH',
                data: {
                    r2ImageEnabled: form.enabled,
                    r2ImageBucket: form.bucket,
                    r2ImagePrefix: form.prefix,
                    r2ImagePublicBase: form.publicBase,
                    r2ImageQuotaGB: form.quotaGB,
                },
            });
            if (res.data?.code === 200) {
                message.success('图库存储设置已保存');
                dispatch(adminApi.util.invalidateTags(['WebSettings']));
                dispatch(galleryApi.util.invalidateTags(['R2Usage']));
            } else {
                // 域名格式不对、配额不是正数时后端会整笔拒绝（`update_web_info`）——
                // 原因必须原样显示，否则用户只会看到"保存了但没生效"
                message.error(res.data?.message || '保存失败');
            }
        } catch {
            message.error('保存失败');
        } finally {
            setSaving(false);
        }
    };

    // 派生量（判据住在 utils/r2Quota.ts 一处）
    const text = usageText(usage);
    // 读数不可信时**不画百分比**：`usagePercent` 对 limit<=0 返回 100，那是"算不出来"
    // 的表达，印在条子上的 "100%" 会变成一句假话
    const pct = usage && !usage.listError ? usagePercent(usage.usedBytes, usage.limitBytes) : null;

    return (
        <div className='r2_storage'>
            <div style={{ marginBottom: 4 }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBottom: 4 }}>
                    <span style={{ fontSize: 13, color: text.ok ? 'inherit' : '#999' }}>{text.text}</span>
                    <Button size="small" loading={refreshing} onClick={() => { void loadUsage({ refresh: true }); }}>刷新用量</Button>
                </div>
                <Progress
                    percent={pct === null ? 0 : pct}
                    status={pct === null ? 'normal' : (pct >= 100 ? 'exception' : 'active')}
                    strokeColor={pct === null ? '#bfbfbf' : undefined}
                    showInfo={false}
                />
                <span style={{ fontSize: 12, color: text.ok ? '#999' : '#c88' }}>
                    凭据来源：{usage?.credsSource || '未配置（图库走本机磁盘）'}
                </span>
            </div>

            <Space direction="vertical" size={12} style={{ width: '100%' }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
                    <Switch
                        checked={form.enabled}
                        onChange={(v) => setForm({ ...form, enabled: v })}
                    />
                    <span>启用 R2 图床（关闭时图片存本机磁盘）</span>
                </div>

                <Input
                    addonBefore="桶名"
                    placeholder="图库专用的 R2 桶（别用部署桶）"
                    value={form.bucket}
                    onChange={(e) => setForm({ ...form, bucket: e.target.value })}
                />
                <Input
                    addonBefore="前缀"
                    placeholder="gallery（对象键的命名空间，两端斜杠会自动去掉）"
                    value={form.prefix}
                    onChange={(e) => setForm({ ...form, prefix: e.target.value })}
                />
                <Input
                    addonBefore="公开域名"
                    placeholder="https://img.example.com（桶要开公开读）"
                    value={form.publicBase}
                    onChange={(e) => setForm({ ...form, publicBase: e.target.value })}
                />
                <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
                    <span style={{ whiteSpace: 'nowrap' }}>配额</span>
                    <InputNumber
                        min={0.1}
                        step={0.5}
                        style={{ width: 140 }}
                        value={form.quotaGB}
                        onChange={(v) => setForm({ ...form, quotaGB: v as number | null })}
                    />
                    <span>GB（超过就拒绝上传，防止产生账单）</span>
                </div>

                <div style={{ display: 'flex', justifyContent: 'flex-end' }}>
                    <Button type="primary" loading={saving} onClick={save} style={{ width: 100 }}>保存</Button>
                </div>

                <Alert
                    type="warning"
                    showIcon
                    message="换公开域名会让存量图片全部失效"
                    description="图库里存的是完整地址。域名一改，已上传的图就会 404，而且删不掉（系统认不出它们属于哪个桶）—— 想换域名请先想清楚存量图怎么办。"
                />
                <Alert
                    type="info"
                    showIcon
                    message="凭据不在这里填"
                    description="服务端 .env 里的 R2_ENDPOINT / R2_ACCESS_KEY / R2_SECRET_KEY 才是凭据；这里只存桶名、前缀、域名、配额与开关。桶要先在 Cloudflare 那边开好「公开读」，并把桶加进那枚 Access Key 的范围里。"
                />
            </Space>
        </div>
    );
};

export default R2Storage;
