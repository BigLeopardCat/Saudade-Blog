import {configureStore} from "@reduxjs/toolkit";
import userReducer from "./components/user.tsx";
import talksReducer from "./components/talks.tsx";
import categoriesReducer from "./components/categories.tsx";
import tagReducer from "./components/tags.tsx";
import { setupListeners } from '@reduxjs/toolkit/query';
import {
    AGENT_TURN_DONE_EVENT,
    hasCatalogMutation,
    hasFavoriteMutation,
    hasGalleryMutation,
} from '../components/UserCenter/agentTurn';
import { catalogApi } from './catalogApi';
import {galleryApi} from '../apis/galleryApi';
import {privateApi, FAVORITES_CHANGED_EVENT, UNREAD_CHANGED_EVENT} from '../apis/privateApi';
import {supportApi} from '../apis/supportApi';

const store = configureStore({
    reducer: {
        user: userReducer,
        talks: talksReducer,
        categories: categoriesReducer,
        tags: tagReducer,
        [catalogApi.reducerPath]: catalogApi.reducer,
        [galleryApi.reducerPath]: galleryApi.reducer,
        [privateApi.reducerPath]: privateApi.reducer,
        [supportApi.reducerPath]: supportApi.reducer,
    },
    middleware: getDefaultMiddleware => getDefaultMiddleware().concat(catalogApi.middleware, galleryApi.middleware, privateApi.middleware, supportApi.middleware),
})

setupListeners(store.dispatch);
let delayedUnreadTimer: ReturnType<typeof setTimeout> | null = null;
window.addEventListener(AGENT_TURN_DONE_EVENT, event => {
    // Always refresh unread badge after any Agent turn (Tier 1 writes & async fulfillers
    // may create notifications without a confirmation card).
    store.dispatch(privateApi.util.invalidateTags(['Unread']));
    store.dispatch(supportApi.util.invalidateTags(['Support']));
    if (delayedUnreadTimer) clearTimeout(delayedUnreadTimer);
    delayedUnreadTimer = setTimeout(() => {
        store.dispatch(privateApi.util.invalidateTags(['Unread']));
    store.dispatch(supportApi.util.invalidateTags(['Support']));
    }, 3500);
    if (hasCatalogMutation(event)) {
        store.dispatch(catalogApi.util.invalidateTags(['Search']));
    }
    if (hasGalleryMutation(event)) {
        store.dispatch(galleryApi.util.invalidateTags(['Images','Folders','Transfers']));
    }
    if (hasFavoriteMutation(event)) {
        store.dispatch(privateApi.util.invalidateTags(['Favorites','FavoriteState']));
    }
});

window.addEventListener(FAVORITES_CHANGED_EVENT, () => {
    store.dispatch(privateApi.util.invalidateTags(['Favorites','FavoriteState']));
});
window.addEventListener(UNREAD_CHANGED_EVENT, () => store.dispatch(privateApi.util.invalidateTags(['Unread'])));

function resetPrivateQueries() {
    if (delayedUnreadTimer) {
        clearTimeout(delayedUnreadTimer);
        delayedUnreadTimer = null;
    }
    for (const query of store.dispatch(privateApi.util.getRunningQueriesThunk())) query.abort();
    for (const query of store.dispatch(galleryApi.util.getRunningQueriesThunk())) query.abort();
    for (const query of store.dispatch(supportApi.util.getRunningQueriesThunk())) query.abort();
    store.dispatch(privateApi.util.resetApiState());
    store.dispatch(galleryApi.util.resetApiState());
    store.dispatch(supportApi.util.resetApiState());
}
window.addEventListener('auth-change', resetPrivateQueries);
window.addEventListener('storage', event => {
    if (event.key === 'tokenKey' || event.key === null) resetPrivateQueries();
});

export type AppDispatch=typeof store.dispatch;
export type RootState=ReturnType<typeof store.getState>;
export default store
