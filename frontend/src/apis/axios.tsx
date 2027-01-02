import {clearAuthToken, isCookieSessionMarker} from '../utils/authSession';
import axios from "axios";
import type { AxiosError, InternalAxiosRequestConfig } from "axios";
import getToken from "./getToken.tsx"
import { message } from "antd";
import { runtimeBaseURL } from "../utils/runtimeApi";
import { reportError } from "../utils/report";
import { isOwnReport, shouldReportStatus } from "../utils/reportCore";
import { isMutatingMethod, readCsrfToken } from "../utils/csrf";

type AuthAxiosConfig = InternalAxiosRequestConfig & { _authSession?: string | null };

const http = axios.create({
    baseURL: runtimeBaseURL,
    timeout: 15000,
    withCredentials: true,
})

// 添加请求拦截器
http.interceptors.request.use(
    function (config) {
        const token = getToken();
        (config as AuthAxiosConfig)._authSession = token;
        if (token && !isCookieSessionMarker(token)) {
            // 正式浏览器会话走 HttpOnly Cookie + CSRF，仅对非 Cookie 会话（如测试夹具）保留 Bearer
            config.headers.Authorization = token.startsWith('Bearer ') ? token : 'Bearer ' + token;
        }
        if (isMutatingMethod(config.method)) {
            const csrf = readCsrfToken();
            if (csrf) config.headers['X-CSRF-Token'] = csrf;
        }
        return config;
    },
    function (error) {
        return Promise.reject(error);
    }
);

/** Report failed XHR requests while excluding cancellations and report recursion. */
function reportApiFailure(error: AxiosError) {
    if (error.code === 'ERR_CANCELED') return;
    const config = error.config;
    const method = (config?.method || 'get').toUpperCase();
    // 相对路径（`/api/x`）看不出同源还是跨源，拼上 baseURL 才是真实请求地址
    const path = config?.url || '';
    const fullUrl = (config?.baseURL || '') + path;
    if (isOwnReport(fullUrl) || isOwnReport(path)) return;

    const status = error.response?.status;
    if (shouldReportStatus(status)) {
        reportError({
            type: 'http_status',
            message: `${status} ${method} ${path}`,
            url: fullUrl,
        });
    } else if (!status) {
        // 没有 response = 请求根本没走完：网络断了 / 被拦截 / 15s 超时（ECONNABORTED）
        reportError({
            type: 'fetch_fail',
            message: `${error.code || 'NETWORK'} ${method} ${path}`,
            url: fullUrl,
        });
    }
    // 剩下的情况（401/403 等被 shouldReportStatus 挡掉的）不报：见 reportCore 里那段注释
}

// 添加响应拦截器
http.interceptors.response.use(
    function (response) {
        return response;
    },
    function (error) {
        if (error.response && error.response.status === 401) {
            // 清除本地过期的会话标记（cookie 会话无 Authorization 头，使用请求发出时记录的会话锚点）
            const cfg = error.config as AuthAxiosConfig | undefined;
            const sent = cfg?._authSession ?? (typeof cfg?.headers?.Authorization === 'string' ? cfg.headers.Authorization : null);
            if (typeof sent !== 'string' || !sent || !clearAuthToken(sent)) return Promise.reject(error);
            // 提示用户
            message.error("登录状态已过期，请重新登录");
            // 延时 1 秒后跳转，让用户看得到提示
            setTimeout(() => {
                if (!getToken()) window.location.href = "/login";
            }, 1000);
        // 403 is a permission failure; keep the authenticated session.
        }
        reportApiFailure(error);
        return Promise.reject(error);
    }
);

export default http
