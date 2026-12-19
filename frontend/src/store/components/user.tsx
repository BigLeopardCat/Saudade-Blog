import { createSlice, PayloadAction } from '@reduxjs/toolkit';
import http from '../../apis/axios.tsx';
import { Dispatch } from 'react';
import UserState from "../../interface/UserState";
import UserData from "../../interface/UserData";
import {SocialType} from "../../interface/SocialType";

const initialState: UserState = {
    token: localStorage.getItem('tokenKey') || null,
    avatar: '',
    talk: '',
    name: '',
    social: null,
    blogTitle: '',
    blogIcp: '',
    blogPublicIcp: '',
    blogCopyright: ''
};

const userSlice = createSlice({
    name: 'user',
    initialState,
    reducers: {
        setToken: (state: UserState, action: PayloadAction<{ token: string }>) => {
            state.token = action.payload.token;
            localStorage.setItem('tokenKey', action.payload.token);
            window.dispatchEvent(new CustomEvent('auth-change'));
        },
        setUserInfo: (state: UserState,action: PayloadAction<{avatar:string,talk:string,name:string,blogTitle: string,blogIcp: string,blogPublicIcp: string,blogCopyright: string}>) => {
            state.avatar = action.payload.avatar;
            state.talk = action.payload.talk;
            state.name = action.payload.name;
            state.blogIcp = action.payload.blogIcp;
            state.blogTitle = action.payload.blogTitle
            state.blogPublicIcp = action.payload.blogPublicIcp;
            state.blogCopyright = action.payload.blogCopyright;
        },
        setSocial: (state: UserState,action: PayloadAction<SocialType>) => {
            state.social = action.payload
        }
    },
});

const { setToken,setUserInfo,setSocial } = userSlice.actions;
const userReducer = userSlice.reducer;

const fetchToken = (data: UserData) => {
    return async (dispatch: Dispatch<PayloadAction<{ token: string }>>) => {
        // 不要在 try/catch 里只写 `throw error`：调用方照样收到 rejected promise，
        // 包一层只是把同一个异常多搬一次手。
        const res = await http({
            url: '/api/login',
            method: 'POST',
            data: data
        });

        if (res.data.code === 200) {
            const token = res.data.data;
            dispatch(setToken({ token: token}));
            return { status: 200 };
        } else {
            return { status: res.data.code || 500, message: res.data.message || '登录失败' };
        }
    };
};

let userInfoFetchedAt = 0;
let userInfoInflight: Promise<boolean> | null = null;
let socialFetchedAt = 0;
let socialInflight: Promise<void> | null = null;

export function resetPublicProfileCache() {
    userInfoFetchedAt = 0;
    userInfoInflight = null;
    socialFetchedAt = 0;
    socialInflight = null;
}

const fetchUserInfo = (opts?: { ttlMs?: number }) => {
    return async (dispatch: Dispatch<PayloadAction<{avatar:string,talk:string}>>) => {
        const ttlMs = opts?.ttlMs ?? 0;
        if (ttlMs > 0 && userInfoFetchedAt > 0 && Date.now() - userInfoFetchedAt < ttlMs) {
            return true;
        }
        if (userInfoInflight) return userInfoInflight;
        userInfoInflight = (async () => {
            try {
                const userinfo = await http({
                    url: '/api/public/user',
                    method: "GET"
                })
                if (userinfo.status !== 200 || userinfo.data?.code !== 200
                    || !userinfo.data.data || typeof userinfo.data.data !== 'object'
                    || Array.isArray(userinfo.data.data)) return false;
                const s = (v: unknown) => (typeof v === 'string' ? v : '')
                const res = {
                    avatar: s(userinfo.data.data.userAvatar),
                    talk: s(userinfo.data.data.userTalk),
                    name: s(userinfo.data.data.blogAuthor),
                    blogTitle: s(userinfo.data.data.blogTitle),
                    blogIcp: s(userinfo.data.data.blogIcp),
                    blogPublicIcp: s(userinfo.data.data.blogPublicIcp),
                    blogCopyright: s(userinfo.data.data.blogCopyright),
                }
                dispatch(setUserInfo(res))
                userInfoFetchedAt = Date.now();
                return true;
            } catch {
                // Public site metadata failing does not invalidate the visitor's credentials.
                return false;
            } finally {
                userInfoInflight = null;
            }
        })();
        return userInfoInflight;
    }
}

const fetchSocial = (opts?: { ttlMs?: number }) => {
    return async (dispatch: Dispatch<PayloadAction<SocialType>>) => {
        const ttlMs = opts?.ttlMs ?? 0;
        if (ttlMs > 0 && socialFetchedAt > 0 && Date.now() - socialFetchedAt < ttlMs) {
            return;
        }
        if (socialInflight) return socialInflight;
        socialInflight = (async () => {
            try {
                const social = await http({
                    url: '/api/public/social',
                    method: "GET"
                })
                if (social.status === 200 && social.data?.code === 200 && social.data.data) {
                    dispatch(setSocial(social.data.data))
                    socialFetchedAt = Date.now();
                }
            } catch {
                console.error('Failed to fetch social');
            } finally {
                socialInflight = null;
            }
        })();
        return socialInflight;
    }
}


export { setToken, fetchToken,fetchUserInfo,fetchSocial };
export default userReducer;
