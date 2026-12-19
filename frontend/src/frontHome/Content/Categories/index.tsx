import {t as tr, useLocale} from '../../../i18n';
import SweepLoading from '../../../components/SweepLoading'
import './index.sass'
import { useEffect, useRef, useState } from "react";
import {useNavigate, useParams} from "react-router-dom";
import { useSelector } from "react-redux";
import { categoryList } from "../../../store/components/categories.tsx";
import {NoteType} from "../../../interface/NoteType";
import { motion } from "framer-motion";
import dayjs from "dayjs";
import scrollToTop from "../../../utils/scrollToTop.tsx";
import {searchNotes} from "../../../apis/NoteMethods.tsx";
import {useLiveRefresh} from "../../../utils/liveRefresh.ts";
import {ok} from "../../../apis/ProfileMethods";
import {createRequestScope} from "../../../utils/requestScope";
import AssetImage from "../../../components/AssetImage";
import SeoHelmet from "../../../components/SeoHelmet";
const CategoryResource = ({id, categoryTitle}: {id: string, categoryTitle?: string}) => {
    useLocale();
    const [articleList, setArticleList] = useState<NoteType[]>([]);
    const [loading, setLoading] = useState(!!categoryTitle);
    const [failed, setFailed] = useState(false);
    const scope = useRef(createRequestScope()).current;
    const navigate = useNavigate();

    const loadArticles = () => {
        if (!categoryTitle) return;
        setFailed(false);
        return scope.run('articles', signal => searchNotes({
            categories: categoryTitle,
            status: 'public'
        }, signal), {
            success: (res) => {
                if (!ok(res) || !Array.isArray(res.data.data)) throw new Error('获取失败');
                setArticleList(res.data.data);
            },
            error: () => setFailed(true),
            settled: () => setLoading(false),
        });
    };

    useEffect(() => {
        scope.activate();
        scrollToTop();
        loadArticles();
        return () => scope.dispose();
        // The keyed resource is replaced whenever id or title changes.
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, []);

    useLiveRefresh(loadArticles, { poll: false });

    return (
        <div className="CategoriesContainer">
            <SeoHelmet title={categoryTitle ? tr("分类-{0}", {"0": categoryTitle}) : tr("分类")} url={`/category/${id}`} />
            <h2>{tr("分类")}{categoryTitle ? `-${categoryTitle}` : ''}</h2>
            {!categoryTitle ? <p role="status">{tr("分类不存在或分类目录尚未加载，请稍后重试。")}</p>
                : loading ? <p role="status">{tr("正在加载文章…")}</p>
                : failed ? <p role="alert">{tr("文章列表加载失败，")}<button type="button" onClick={loadArticles}>{tr("重试")}</button></p>
                : <h3>{tr("共 {count} 篇文章", {count: articleList.length})}</h3>}
            {categoryTitle && !loading && !failed && articleList.length === 0 && <p>{tr("这个分类还没有公开文章。")}</p>}
            <ul className='ArticleList'>
                {articleList.map((item: NoteType,index) =>
                    <motion.li
                        key={item.noteKey}
                        initial={{ opacity: 0, y: -14 }}
                        animate={{ opacity: 1, y: 0 }}
                        transition={{ duration: 0.14, delay: Math.min(index, 6) * 0.05, ease: "easeOut" }}
                        className="categoryCardItem"
                        onClick={() => navigate(`/article/${item.noteKey}`)}
                    >
                        <AssetImage pending={<SweepLoading/>} alt={item.noteTitle} src={item.cover}/>
                        <div className='article'>
                            <div className="articleTop">
                                <h2 title={item.noteTitle}>{item.noteTitle}</h2>
                                {item.isTop===1&&<span className="articlePin"><i
                                    className="iconfont icon-tuding" style={{fontSize: 20,color:'var(--washi-pink-deep)'}}></i></span>}
                            </div>
                            {item.description && <p className="articleDesc">{item.description}</p>}
                            <div className='articleFooter'>
                                <span className='post-date'><i className="iconfont icon-naozhong icon" aria-hidden="true"></i>{tr("发布于")} {dayjs(item.updateTime).format('YYYY-MM-DD')}</span>
                                <span className='readMore'>{tr("阅读全文→")}</span>
                            </div>
                        </div>
                    </motion.li>)}
            </ul>
        </div>
    );
}

const Categories = () => {
    useLocale();
    const {id = ''} = useParams();
    const categories = useSelector((state: {categories: categoryList}) => state.categories.categories);
    const title = categories.find(item => item.pathName === id)?.categoryTitle;
    return <CategoryResource key={JSON.stringify([id, title])} id={id} categoryTitle={title} />;
}

export default Categories;
