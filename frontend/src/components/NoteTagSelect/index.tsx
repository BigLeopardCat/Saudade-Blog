import React, {useMemo, useRef, useState} from "react";
import {Button, ColorPicker, Divider, Input, Select, Space, Tag, message} from "antd";
import {useDispatch, useSelector} from "react-redux";
import type {AppDispatch} from "../../store";
import {addTagOne, flattenTagOptions} from "../../apis/TagMethods.tsx";
import {fetchTags} from "../../store/components/tags.tsx";
import {catalogApi} from "../../store/catalogApi";
import {ok, errMsg} from "../../apis/ProfileMethods";
import {DEFAULT_TAG_COLOR, TAXONOMY_COLOR_PRESETS, TAXONOMY_SWATCHES, resolveHexColor} from "../../utils/taxonomyColors";

interface NoteTagSelectProps {
    value?: number[];
    onChange?: (value: number[]) => void;
    /** 是否允许就地新建（搜索表单这种纯筛选场景传 false） */
    allowCreate?: boolean;
    placeholder?: string;
    style?: React.CSSProperties;
    disabled?: boolean;
}

function colorForName(name: string): string {
    let hash = 0;
    for (let i = 0; i < name.length; i++) {
        hash = (hash * 31 + name.charCodeAt(i)) % 100000;
    }
    return TAXONOMY_SWATCHES[hash % TAXONOMY_SWATCHES.length];
}

const NoteTagSelect: React.FC<NoteTagSelectProps> = ({
    value,
    onChange,
    allowCreate = true,
    placeholder = '请选择文章标签（可搜索，也可直接新建）',
    style,
    disabled,
}) => {
    const dispatch = useDispatch<AppDispatch>();
    const tagList = useSelector((state: {tags: {tag: unknown[]}}) => state.tags.tag);
    const [newTagName, setNewTagName] = useState('');
    const [newTagColor, setNewTagColor] = useState<string>('');
    const [creating, setCreating] = useState(false);

    const options = useMemo(() => flattenTagOptions(tagList), [tagList]);
    const colorOf = useMemo(() => {
        const map = new Map<number, string | undefined>();
        options.forEach(opt => map.set(opt.value, opt.color));
        return map;
    }, [options]);

    /** 丢弃字典中不存在的 id；空数组仍触发 onChange，以便明确清空标签。 */
    const safeValue = useMemo(
        () => (Array.isArray(value) ? value.filter(v => colorOf.has(v)) : []),
        [value, colorOf],
    );

    const createLock = useRef(false);
    const handleCreate = async () => {
        if (createLock.current) return;
        const title = newTagName.trim();
        if (!title) {
            message.warning('请输入标签名');
            return;
        }
        createLock.current = true;
        setCreating(true);
        try {
            const chosenColor = newTagColor || colorForName(title);
            const res = await addTagOne({title, color: resolveHexColor(chosenColor, DEFAULT_TAG_COLOR)});
            if (!ok(res)) { message.error(errMsg(res, '新建失败，请重试')); return; }
            const newId = Number(res?.data?.data);
            try {
                // A pre-write read must finish before requesting the dictionary
                // that contains the newly created ID (forceRefetch still dedupes).
                const pending = dispatch(catalogApi.util.getRunningQueryThunk('tags', undefined));
                if (pending) await pending;
                await dispatch(fetchTags(true)).unwrap();
            } catch {
                // The write is already confirmed. Never offer to repeat it just
                // because the following read failed.
                setNewTagName('');
                message.warning(`标签「${title}」已创建，列表刷新失败，请刷新后选择`);
                return;
            }
            if (Number.isInteger(newId) && newId > 0) {
                onChange?.([...safeValue, newId]);
            } else {
                message.warning(`标签「${title}」已创建，请在下拉里再次选择它`);
            }
            setNewTagName('');
            setNewTagColor('');
            message.success(`已新建标签「${title}」`);
        } catch {
            message.error('新建失败（标签名可能已存在）');
        } finally {
            createLock.current = false;
            setCreating(false);
        }
    };

    return (
        <Select
            mode="multiple"
            value={safeValue}
            onChange={(v) => onChange?.(v as number[])}
            options={options}
            optionFilterProp="keywords"
            placeholder={placeholder}
            style={{width: '100%', ...style}}
            disabled={disabled}
            maxTagCount="responsive"
            allowClear
            showSearch
            // 标签按字典里的颜色上色，与文章卡片上的观感一致
            tagRender={(props) => {
                const {label, value: id, closable, onClose} = props;
                return (
                    <Tag
                        color={colorOf.get(id as number)}
                        closable={closable}
                        onClose={onClose}
                        style={{marginInlineEnd: 4}}
                    >
                        {label}
                    </Tag>
                );
            }}
            // antd 5.29 起 dropdownRender 已弃用（控制台 warn），popupRender 是等价替代
            popupRender={(menu) => (
                <>
                    {menu}
                    {allowCreate && (
                        <>
                            <Divider style={{margin: '4px 0'}}/>
                            <Space style={{padding: '0 8px 8px'}} align="center">
                                <ColorPicker
                                    size="small"
                                    disabledAlpha
                                    format="hex"
                                    presets={TAXONOMY_COLOR_PRESETS}
                                    value={newTagColor || (newTagName.trim() ? colorForName(newTagName.trim()) : DEFAULT_TAG_COLOR)}
                                    onChange={(c) => setNewTagColor(resolveHexColor(c, DEFAULT_TAG_COLOR))}
                                />
                                <Input
                                    size="small"
                                    value={newTagName}
                                    placeholder="新建一级标签，如「后端」"
                                    onChange={(e) => setNewTagName(e.target.value)}
                                    onPressEnter={handleCreate}
                                    onMouseDown={(e) => e.preventDefault()}
                                    style={{width: 170}}
                                />
                                <Button size="small" type="primary" loading={creating} onClick={handleCreate}>
                                    新建
                                </Button>
                            </Space>
                        </>
                    )}
                </>
            )}
        />
    );
};

export default NoteTagSelect;
