import { Input, Modal, Radio } from 'antd';
import { ROLE_LABEL, roleLabel, canManageCredentials } from '../../../utils/auth.ts';
import type { TempUser } from './tempUsers.ts';
import { MUTE_DURATIONS, roleRank } from './helpers.ts';

export interface UserModalsProps {
    authToken: string | null;
    credentialOwner: string | null;
    credentialPending: boolean;
    statusTarget: TempUser | null;
    statusNext: boolean;
    onConfirmStatus: () => void;
    onCloseStatus: () => void;
    muteTarget: TempUser | null;
    muteHours: number;
    onMuteHoursChange: (h: number) => void;
    onConfirmMute: () => void;
    onCloseMute: () => void;
    unmuteTarget: TempUser | null;
    onConfirmUnmute: () => void;
    onCloseUnmute: () => void;
    roleTarget: TempUser | null;
    roleNext: string;
    onConfirmRole: () => void;
    onCloseRole: () => void;
    pwModalOpen: boolean;
    pwTarget: TempUser | null;
    pwNewPassword: string;
    onPwChange: (v: string) => void;
    onConfirmPw: () => void;
    onClosePw: () => void;
    notifyTarget: TempUser | null;
    notifyTitle: string;
    notifyContent: string;
    onNotifyTitleChange: (v: string) => void;
    onNotifyContentChange: (v: string) => void;
    onConfirmNotify: () => void;
    onCloseNotify: () => void;
    recoveryModalOpen: boolean;
    recoveryTarget: TempUser | null;
    recoveryCode: string;
    onCloseRecovery: () => void;
}

export function UserModals({
    authToken,
    credentialOwner,
    credentialPending,
    statusTarget,
    statusNext,
    onConfirmStatus,
    onCloseStatus,
    muteTarget,
    muteHours,
    onMuteHoursChange,
    onConfirmMute,
    onCloseMute,
    unmuteTarget,
    onConfirmUnmute,
    onCloseUnmute,
    roleTarget,
    roleNext,
    onConfirmRole,
    onCloseRole,
    pwModalOpen,
    pwTarget,
    pwNewPassword,
    onPwChange,
    onConfirmPw,
    onClosePw,
    notifyTarget,
    notifyTitle,
    notifyContent,
    onNotifyTitleChange,
    onNotifyContentChange,
    onConfirmNotify,
    onCloseNotify,
    recoveryModalOpen,
    recoveryTarget,
    recoveryCode,
    onCloseRecovery,
}: UserModalsProps) {
    return (
        <>
            <Modal
                title={(statusNext ? '冻结账号 - ' : '解冻账号 - ') + (statusTarget?.username || '')}
                open={!!statusTarget}
                onOk={onConfirmStatus}
                onCancel={onCloseStatus}
                okText={statusNext ? '冻结' : '解冻'}
                cancelText="取消"
                okButtonProps={{ danger: statusNext, className: 'tu-status-ok' }}
                cancelButtonProps={{ className: 'tu-status-cancel' }}
                width={420}
            >
                <div style={{ marginTop: 12, lineHeight: 1.7 }}>
                    <div>
                        确定要{statusNext ? '冻结' : '解冻'}
                        <strong>{statusTarget?.username}</strong> 吗？
                    </div>
                    <div style={{ marginTop: 8, color: 'var(--washi-ink-2, #7c6584)' }}>
                        {statusNext
                            ? '冻结后：该账号无法再登录，已登录的网页会话立即失效；解冻后需要重新登录，冻结前的登录状态不会恢复。'
                            : '解冻后：该账号可以重新登录；它冻结前的登录状态不会恢复。'}
                    </div>
                </div>
            </Modal>

            <Modal
                title={'禁言账号 - ' + (muteTarget?.username || '')}
                open={!!muteTarget}
                onOk={onConfirmMute}
                onCancel={onCloseMute}
                okText="禁言"
                cancelText="取消"
                okButtonProps={{ className: 'tu-mute-ok' }}
                cancelButtonProps={{ className: 'tu-mute-cancel' }}
                width={440}
            >
                <div style={{ marginTop: 12, lineHeight: 1.7 }}>
                    <div>
                        确定要禁言 <strong>{muteTarget?.username}</strong> 吗？
                    </div>
                    <div style={{ marginTop: 8 }}>
                        <Radio.Group
                            className="tu-mute-duration"
                            value={muteHours}
                            onChange={(e) => onMuteHoursChange(e.target.value)}
                        >
                            {MUTE_DURATIONS.map((d) => (
                                <Radio key={d.hours} value={d.hours}>{d.label}</Radio>
                            ))}
                        </Radio.Group>
                    </div>
                    <div style={{ marginTop: 8, color: 'var(--washi-ink-2, #7c6584)' }}>
                        禁言期间：该账号不能发布文章评论与留言，这两处提交会被直接拒绝。
                        其余一切照常——仍可登录、浏览文章、与泠月喵对话，点赞也不受影响。
                    </div>
                </div>
            </Modal>

            <Modal
                title={'解除禁言 - ' + (unmuteTarget?.username || '')}
                open={!!unmuteTarget}
                onOk={onConfirmUnmute}
                onCancel={onCloseUnmute}
                okText="解除禁言"
                cancelText="取消"
                okButtonProps={{ className: 'tu-unmute-ok' }}
                cancelButtonProps={{ className: 'tu-unmute-cancel' }}
                width={420}
            >
                <div style={{ marginTop: 12, lineHeight: 1.7 }}>
                    <div>
                        确定要解除 <strong>{unmuteTarget?.username}</strong> 的禁言吗？
                    </div>
                    <div style={{ marginTop: 8, color: 'var(--washi-ink-2, #7c6584)' }}>
                        解禁后该账号可以立即发布评论与留言。这与冻结无关：期间它的登录
                        状态一直有效，不受本次操作影响。
                    </div>
                </div>
            </Modal>

            <Modal
                title={'变更身份 - ' + (roleTarget?.username || '')}
                open={!!roleTarget}
                onOk={onConfirmRole}
                onCancel={onCloseRole}
                okText={'改成' + (ROLE_LABEL[roleNext] || roleNext)}
                cancelText="取消"
                okButtonProps={{
                    danger: roleRank(roleNext) < roleRank(roleTarget?.role),
                    className: 'tu-role-ok',
                }}
                cancelButtonProps={{ className: 'tu-role-cancel' }}
                width={420}
            >
                <div style={{ marginTop: 12, lineHeight: 1.7 }}>
                    <div>
                        把 <strong>{roleTarget?.username}</strong> 的身份从
                        「{roleLabel(roleTarget?.role)}」改为
                        「{ROLE_LABEL[roleNext] || roleNext}」
                    </div>
                    <div style={{ marginTop: 8, color: 'var(--washi-ink-2, #7c6584)' }}>
                        {roleRank(roleNext) < roleRank(roleTarget?.role)
                            ? '这是收窄权限：改完他就没有现在这些能力了。'
                            : '这是放宽权限：改完他能做的事比现在多。'}
                        该账号的登录状态会立即失效，需要重新登录。
                    </div>
                </div>
            </Modal>

            <Modal
                title={'修改密码 - ' + (pwTarget?.username || '')}
                open={pwModalOpen && credentialOwner === authToken && !!pwTarget && canManageCredentials(authToken, pwTarget)}
                confirmLoading={credentialPending}
                onOk={onConfirmPw}
                onCancel={onClosePw}
                okText="确认修改"
                cancelText="取消"
                forceRender
            >
                <div style={{ marginTop: 16 }}>
                    {pwModalOpen && (
                        <Input.Password
                            name="change-account-password"
                            autoComplete="new-password"
                            placeholder="输入新密码（至少 8 位）"
                            value={pwNewPassword}
                            onChange={e => onPwChange(e.target.value)}
                            maxLength={128}
                        />
                    )}
                </div>
            </Modal>

            <Modal
                title={'发通知 - ' + (notifyTarget?.username || '')}
                open={!!notifyTarget}
                onOk={onConfirmNotify}
                onCancel={onCloseNotify}
                okText="发送"
                cancelText="取消"
                okButtonProps={{
                    disabled: !notifyContent.trim(),
                    className: 'tu-notify-ok',
                }}
                cancelButtonProps={{ className: 'tu-notify-cancel' }}
                width={520}
                forceRender
            >
                {notifyTarget && (
                    <div style={{ marginTop: 12, display: 'flex', flexDirection: 'column', gap: 10 }}>
                        <div style={{ color: 'var(--washi-ink-2, #7c6584)' }}>
                            这条通知会出现在 <strong>{notifyTarget.username}</strong> 的个人中心，
                            发出后无法撤回。标题留空则显示为「站内通知」。
                        </div>
                        <Input
                            className="tu-notify-title"
                            name="notice-title"
                            autoComplete="off"
                            placeholder="标题（可留空）"
                            maxLength={128}
                            value={notifyTitle}
                            onChange={e => onNotifyTitleChange(e.target.value)}
                        />
                        <Input.TextArea
                            className="tu-notify-body counter-room"
                            name="notice-content"
                            autoComplete="off"
                            placeholder="通知内容（必填）"
                            rows={5}
                            maxLength={1000}
                            showCount
                            value={notifyContent}
                            onChange={e => onNotifyContentChange(e.target.value)}
                        />
                    </div>
                )}
            </Modal>

            <Modal
                title={'一次性恢复码 - ' + (recoveryTarget?.username || '')}
                open={recoveryModalOpen && credentialOwner === authToken && !!recoveryTarget && canManageCredentials(authToken, recoveryTarget)}
                footer={null}
                onCancel={onCloseRecovery}
            >
                <p>请通过安全渠道把下面恢复码交给用户。恢复码 15 分钟内有效，生成新码会立即使旧码失效。</p>
                <Input value={recoveryCode} readOnly />
            </Modal>
        </>
    );
}
