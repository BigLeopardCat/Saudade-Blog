import './index.sass'
import {Space} from "antd";
import {useSelector} from "react-redux";
import {useEffect, useState} from "react";
import {NoteType} from "../../interface/NoteType";
import dayjs from "dayjs";
import {renderNoteTags} from "../../apis/TagMethods.tsx";
import {getNoteFeed} from "../../apis/NoteMethods.tsx";
import {parseNoteTags} from "../../utils/noteTags";
import {useNavigate} from "react-router-dom";
import {SocialType} from "../../interface/SocialType";

/**
 * 从站点设置的 Github 链接里取出**用户名**——ghchart 那个服务只认用户名，
 * 不接受整条 URL。
 *
 * 只认 `github.com/<用户名>` 这种干净的个人主页链接：多一段路径（仓库页、`/orgs/`、
 * 带 query 或 hash）一律返回空串。**宁可不显示，也不猜**——把 `github.com/foo/repo`
 * 里的 "foo" 猜出来、或拿整条 URL 去拼，得到的都是一张必然 404 的图，比不显示更糟。
 */
const githubUserOf = (url?: string): string =>
    (/^(?:https?:\/\/)?(?:www\.)?github\.com\/([A-Za-z0-9-]+)\/?$/.exec((url || '').trim()) || [])[1] || '';

interface ArticleRecordProps {
    // 明暗开关：调用方（Dashboard/Home）传的是布尔值，这里按实际类型收口
    isDark: boolean
}
const ArticleRecord = ({isDark}: ArticleRecordProps) => {
    const navigate = useNavigate();
    const [newNotes,setNewNotes] = useState<NoteType[]>([]);
    const tagList = useSelector((state: {tags: {tag: unknown[]}}) => state.tags.tag)
    const socialGithub = useSelector((state: {user: {social: SocialType}}) => state.user.social?.socialGithub)
    const githubUser = githubUserOf(socialGithub)

    useEffect(() => {
        const controller = new AbortController();
        getNoteFeed({ limit: 20 }, controller.signal)
            .then((res) => {
                const raw = res?.data?.data?.items;
                if (!Array.isArray(raw)) return;
                setNewNotes(raw.map((item: NoteType & { noteTags?: string | number[] }) => ({
                    ...item,
                    noteTags: parseNoteTags(item.noteTags),
                })));
            })
            .catch(() => { /* Keep existing list on cancelled/failed load. */ });
        return () => controller.abort();
    }, []);

    return <div className={`articleRecord${isDark ? ' is-dark' : ''}`}>
        {githubUser && (
            <div className="articleRecordImg">
                <img src={`https://ghchart.rshah.org/409ba5/${githubUser}`} alt={`${githubUser} 的 GitHub 贡献图`} />
            </div>
        )}
        <div className="articleRecordBox">
            <h3 className="articleRecordHeading">最新文章</h3>
            <div className="articleRecordList">
                {newNotes.map(item => (
                    <div
                        className="articleRecordCard in"
                        key={item.key}
                        onClick={() => navigate('/article/' + item.key)}
                    >
                        <div className="articleRecordTop">
                            <h4 className="articleRecordTitle" title={item.noteTitle}>{item.noteTitle}</h4>
                            <div className="post-date">
                                <i className="iconfont icon-naozhong icon" aria-hidden="true"></i>
                                <span>{dayjs(item.updateTime).format('YYYY-MM-DD')}</span>
                            </div>
                        </div>
                        {item.description && (
                            <p className="articleRecordDesc">{item.description}</p>
                        )}
                        <div className="tags">
                            <Space size={[6, 6]} wrap>
                                {renderNoteTags(item.noteTags, tagList, item.noteTagRefs)}
                            </Space>
                        </div>
                    </div>
                ))}
            </div>
        </div>
    </div>
}

export default ArticleRecord;
