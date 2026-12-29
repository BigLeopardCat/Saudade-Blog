import '../../scene.css'
import ArticleCard, {type ArticleCardProps} from '../ArticleCard'
import CoverTextOverlay from '../CoverTextOverlay'
import type {NoteType} from '../../interface/NoteType'
import React, {useEffect, useRef, useState} from 'react'
import {Button, Input, Modal, Segmented, Slider, Switch, Tabs} from 'antd'
import Cropper, {type Area} from 'react-easy-crop'
import {resolveApiAssetUrl} from '../../utils/runtimeApi'
import {CARD_ASPECT, CAROUSEL_ASPECT, DETAIL_ASPECT, COMPLETE_COVER, DEFAULT_CROP, MAX_ZOOM,
    coverCropStyle, cropWindowInImage, type CoverCrop} from '../../utils/coverCrop'
import {
    DEFAULT_COVER_OVERLAY,
    hasCoverOverlay,
    normalizeCoverOverlay,
    sanitizeCoverOverlayDraft,
    type CoverOverlay,
    type CoverOverlayPosition,
    type CoverOverlaySize,
    type CoverOverlayStyle,
    type CoverOverlayTone,
} from '../../utils/coverOverlay'
import './index.sass'

export interface CoverCropResult {
    carousel: CoverCrop
    card: CoverCrop
    overlay: CoverOverlay | null
    dirty: {carousel: boolean; card: boolean; overlay: boolean}
}
interface Props {
    open: boolean
    src: string
    article?: Partial<NoteType>
    cardContext?: Pick<ArticleCardProps, 'categories' | 'tags' | 'name' | 'avatar'>
    initialCarousel?: CoverCrop | null
    initialCard?: CoverCrop | null
    initialOverlay?: CoverOverlay | null
    onCancel: () => void
    onConfirm: (result: CoverCropResult) => void
}

function CropStage({src, aspect, value, onChange, natural}: {
    src: string; aspect: number; value: CoverCrop; onChange: (value: CoverCrop) => void
    natural: {width: number; height: number}
}) {
    const [position, setPosition] = useState({x: 0, y: 0})
    const [zoom, setZoom] = useState(value.z)
    const interacting = useRef(false)
    const initial = useRef(value)
    const win = cropWindowInImage(natural.width, natural.height, aspect, initial.current)
    const area: Area = {
        x: win.x / natural.width * 100, y: win.y / natural.height * 100,
        width: win.w / natural.width * 100, height: win.h / natural.height * 100,
    }
    return <>
        <div className="ccStage" style={{aspectRatio: aspect}}>
            <Cropper image={src} crop={position} zoom={zoom} aspect={aspect}
                objectFit="cover" maxZoom={MAX_ZOOM} onCropChange={setPosition}
                onZoomChange={setZoom} initialCroppedAreaPercentages={area}
                onInteractionStart={() => {interacting.current = true}}
                onCropAreaChange={next => {
                    if (!interacting.current) return
                    onChange({x: next.width < 99.999 ? next.x / (100 - next.width) : 0.5,
                        y: next.height < 99.999 ? next.y / (100 - next.height) : 0.5,
                        z: zoom, fit: 'cover'})
                }}/>
        </div>
        <div className="ccHint">拖动调整主体位置，滚轮或滑块缩放</div>
        <Slider aria-label="封面缩放" min={1} max={MAX_ZOOM} step={0.01} value={zoom}
            onChange={next => {interacting.current = true; setZoom(next)}}/>
    </>
}

const Preview = ({src, value, aspect, label, overlay, variant = 'card', hint}: {
    src: string
    value: CoverCrop
    aspect: number
    label: string
    overlay?: CoverOverlay | null
    variant?: 'card' | 'carousel' | 'detail'
    hint?: string
}) => <div className="ccPreviewItem">
    <div className="ccPreviewLabel">
        <span>{label}</span>
        {hint && <span className="ccPreviewHint">{hint}</span>}
    </div>
    <div className="ccPreviewFrame" style={{aspectRatio: aspect}}>
        <img alt={label} src={src} style={{width: '100%', height: '100%', objectFit: 'cover',
            display: 'block', ...coverCropStyle(value)}}/>
        {overlay && <CoverTextOverlay overlay={overlay} variant={variant}/>}
    </div>
</div>

const CoverCropModal: React.FC<Props> = ({open, src, initialCarousel, initialCard, initialOverlay, article, cardContext,
    onCancel, onConfirm}) => {
    const [tab, setTab] = useState<'carousel' | 'card' | 'overlay'>('card')
    const [card, setCard] = useState<CoverCrop>(DEFAULT_CROP)
    const [carousel, setCarousel] = useState<CoverCrop>(DEFAULT_CROP)
    const [overlayDraft, setOverlayDraft] = useState<CoverOverlay>(DEFAULT_COVER_OVERLAY)
    const [dirty, setDirty] = useState({card: false, carousel: false, overlay: false})
    const [revision, setRevision] = useState(0)
    const [natural, setNatural] = useState<{width: number; height: number} | null>(null)
    const [failed, setFailed] = useState(false)
    const initial = useRef({card: initialCard, carousel: initialCarousel, overlay: initialOverlay})
    initial.current = {card: initialCard, carousel: initialCarousel, overlay: initialOverlay}
    useEffect(() => {
        if (!open) return
        setCard({...initial.current.card ?? DEFAULT_CROP})
        setCarousel({...initial.current.carousel ?? DEFAULT_CROP})
        setOverlayDraft(sanitizeCoverOverlayDraft(initial.current.overlay ?? DEFAULT_COVER_OVERLAY))
        setDirty({card: false, carousel: false, overlay: false})
        setTab('card')
        setRevision(n => n + 1)
        setNatural(null)
        setFailed(false)
        let active = true
        // 只读取尺寸，不读画布像素；原生元素避开组件脚本对 window.Image 的 CORS 包装。
        const image = document.createElement('img')
        image.onload = () => {
            if (active && image.naturalWidth > 0 && image.naturalHeight > 0)
                setNatural({width: image.naturalWidth, height: image.naturalHeight})
            else if (active) setFailed(true)
        }
        image.onerror = () => {if (active) setFailed(true)}
        image.src = resolveApiAssetUrl(src)
        return () => {active = false}
    }, [open, src])
    const source = resolveApiAssetUrl(src)
    const activeOverlay = normalizeCoverOverlay(overlayDraft)
    const previewItem: NoteType = {key: 'preview', noteKey: 'preview', noteTitle: '文章标题', description: '',
        noteTags: [], categories: '', isTop: false, status: 'draft', content: '',
        createTime: new Date(), updateTime: new Date(), ...article, cover: source, coverOverlay: activeOverlay}

    const update = (key: 'carousel' | 'card', value: CoverCrop) => {
        if (key === 'card') setCard(value)
        else setCarousel(value)
        setDirty(prev => ({...prev, [key]: true}))
    }
    const updateOverlay = (patch: Partial<CoverOverlay>) => {
        setOverlayDraft(prev => sanitizeCoverOverlayDraft({...prev, ...patch}))
        setDirty(prev => ({...prev, overlay: true}))
    }
    const detailHint = activeOverlay && !activeOverlay.showOnDetail ? '详情页已关闭叠字（保留原横幅标题）' : undefined

    const pane = (key: 'carousel' | 'card', value: CoverCrop, aspect: number) => <>
        <Segmented aria-label="封面显示方式" value={value.fit ?? 'cover'} options={[
            {label: '完整显示（允许留边）', value: 'contain'},
            {label: '铺满裁切', value: 'cover'},
        ]} onChange={fit => {update(key, {...DEFAULT_CROP, fit: fit as 'cover' | 'contain'})
            setRevision(n => n + 1)}}/>
        <div className="ccBody">
            <div className="ccEditor">
                {value.fit === 'contain'
                    ? <Preview src={source} value={value} aspect={aspect} label="完整图片，不裁切" overlay={activeOverlay} variant={key}/>
                    : natural && <CropStage key={`${src}-${key}-${revision}`} src={source} aspect={aspect}
                        value={value} natural={natural} onChange={next => update(key, next)}/>}
            </div>
            <div className="ccPreviews">
                <div className="ccPreviewItem ccActualCard">
                    <div className="ccPreviewLabel">{key === 'card' ? '文章卡片' : '首页轮播'}</div>
                    <ArticleCard {...cardContext} item={previewItem} preview crop={value} overlay={activeOverlay}
                        featured={key === 'carousel'} number={key === 'carousel' ? 1 : undefined}/>
                </div>
                {key === 'card' && <Preview src={source} value={value} aspect={DETAIL_ASPECT} label="详情横幅"
                    overlay={activeOverlay} variant="detail" hint={detailHint}/>}
            </div>
        </div>
    </>

    const overlayPane = (
        <div className="ccBody ccOverlayBody">
            <div className="ccEditor ccOverlayControls">
                <div className="ccField">
                    <div className="ccFieldHead">
                        <label htmlFor="cc-overlay-title">主文案（不修改原图）</label>
                        {article?.noteTitle && article.noteTitle !== '文章标题' && (
                            <Button type="link" size="small" className="ccFillTitleBtn"
                                onClick={() => updateOverlay({title: article.noteTitle!.slice(0, 60)})}>
                                填入文章标题
                            </Button>
                        )}
                    </div>
                    <Input
                        id="cc-overlay-title"
                        value={overlayDraft.title}
                        maxLength={60}
                        allowClear
                        placeholder="如：深入理解内存映射外设（留空则仅显示副文案或关闭）"
                        onChange={e => updateOverlay({title: e.target.value})}
                    />
                </div>
                <div className="ccField">
                    <div className="ccFieldHead">
                        <label htmlFor="cc-overlay-subtitle">副文案 / 系列角标（可选）</label>
                    </div>
                    <Input
                        id="cc-overlay-subtitle"
                        value={overlayDraft.subtitle}
                        maxLength={80}
                        allowClear
                        placeholder="如：嵌入式笔记 · 第 03 篇"
                        onChange={e => updateOverlay({subtitle: e.target.value})}
                    />
                </div>
                <div className="ccField">
                    <div className="ccFieldHead"><span>排版风格</span></div>
                    <Segmented block size="small" value={overlayDraft.style} options={[
                        {label: '柔和底晕', value: 'gradient'},
                        {label: '磨砂卡片', value: 'glass'},
                        {label: '杂志竖线', value: 'editorial'},
                        {label: '极简角标', value: 'badge'},
                    ]} onChange={v => updateOverlay({style: v as CoverOverlayStyle})}/>
                </div>
                <div className="ccField">
                    <div className="ccFieldHead"><span>文字位置</span></div>
                    <Segmented block size="small" value={overlayDraft.position} options={[
                        {label: '左下', value: 'bottom-left'},
                        {label: '底部居中', value: 'bottom-center'},
                        {label: '画面居中', value: 'center'},
                        {label: '左上', value: 'top-left'},
                    ]} onChange={v => updateOverlay({position: v as CoverOverlayPosition})}/>
                </div>
                <div className="ccFieldRow">
                    <div className="ccField">
                        <div className="ccFieldHead"><span>字色方案</span></div>
                        <Segmented size="small" value={overlayDraft.tone} options={[
                            {label: '浅白', value: 'light'},
                            {label: '暖金', value: 'warm'},
                            {label: '深墨', value: 'dark'},
                        ]} onChange={v => updateOverlay({tone: v as CoverOverlayTone})}/>
                    </div>
                    <div className="ccField">
                        <div className="ccFieldHead"><span>字号</span></div>
                        <Segmented size="small" value={overlayDraft.size} options={[
                            {label: '偏小', value: 'sm'},
                            {label: '标准', value: 'md'},
                            {label: '醒目', value: 'lg'},
                        ]} onChange={v => updateOverlay({size: v as CoverOverlaySize})}/>
                    </div>
                </div>
                <div className="ccField">
                    <div className="ccFieldHead">
                        <span>遮罩衬底强度</span>
                        <span className="ccFieldValue">{Math.round(overlayDraft.scrim * 100)}%</span>
                    </div>
                    <Slider aria-label="遮罩衬底强度" min={0} max={0.85} step={0.05} value={overlayDraft.scrim}
                        onChange={v => updateOverlay({scrim: v})}/>
                </div>
                <div className="ccSwitchRow">
                    <div>
                        <div className="ccSwitchTitle">详情页顶部横幅也显示叠字</div>
                        <div className="ccSwitchDesc">默认关闭，避免与详情页已有主标题卡片重叠；开启时建议将文字放在左上或底部。</div>
                    </div>
                    <Switch checked={overlayDraft.showOnDetail}
                        onChange={checked => updateOverlay({showOnDetail: checked})}/>
                </div>
            </div>
            <div className="ccPreviews">
                <div className="ccPreviewItem ccActualCard">
                    <div className="ccPreviewLabel">文章卡片</div>
                    <ArticleCard {...cardContext} item={previewItem} preview crop={card} overlay={activeOverlay}/>
                </div>
                <div className="ccPreviewItem ccActualCard">
                    <div className="ccPreviewLabel">首页轮播</div>
                    <ArticleCard {...cardContext} item={previewItem} preview crop={carousel} overlay={activeOverlay}
                        featured number={1}/>
                </div>
                <Preview src={source} value={card} aspect={DETAIL_ASPECT} label="详情横幅"
                    overlay={activeOverlay} variant="detail" hint={detailHint}/>
            </div>
        </div>
    )

    return <Modal open={open} onCancel={onCancel} title="封面设置" width={940}
        centered destroyOnHidden transitionName="" className="CoverCropModal" footer={[
            tab === 'overlay' ? (
                <Button key="clear-text" disabled={!hasCoverOverlay(overlayDraft)} onClick={() => {
                    updateOverlay({title: '', subtitle: ''})
                }}>清空文字</Button>
            ) : (
                <Button key="reset" onClick={() => {update(tab, {...COMPLETE_COVER})
                    setRevision(n => n + 1)}}>完整显示</Button>
            ),
            <Button key="cancel" onClick={onCancel}>取消</Button>,
            <Button key="ok" type="primary" disabled={!natural}
                onClick={() => onConfirm({card, carousel, overlay: activeOverlay, dirty})}>确定</Button>,
        ]}>
        {!natural && <p role="status">{failed ? '图片加载失败，请重新选择' : '正在加载图片…'}</p>}
        <Tabs activeKey={tab} onChange={key => setTab(key as typeof tab)} items={[
            {key: 'card', label: '文章卡片 / 详情页', children: pane('card', card, CARD_ASPECT)},
            {key: 'carousel', label: '首页置顶轮播', children: pane('carousel', carousel, CAROUSEL_ASPECT)},
            {key: 'overlay', label: hasCoverOverlay(overlayDraft) ? '封面文字（已开启）' : '封面文字（无损）', children: overlayPane},
        ]}/>
        <p className="ccNote">保留图库原图不做像素改写。封面文字以独立元数据保存，随时可修改或清空；推荐统一使用 16:9 横图（如 1600×900 / 1536×864），主体放在画面中段 65% 安全区。</p>
    </Modal>
}
export default CoverCropModal
