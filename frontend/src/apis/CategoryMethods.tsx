import http from "./axios.tsx";
import {v1Request} from "./v1Adapter";
import React from "react";

interface newCategory{
    color: string
    introduce: string
    categoryTitle: string
    icon: string
    pathName: string
}

function getCategories(signal?: AbortSignal){
    return http({
        url: '/api/public/category',
        signal,
        method: 'GET'
    })
}

function delCategory(key: number){
    return v1Request({
        url: `/api/v1/admin/taxonomy/category/${key}`,
        method: 'DELETE',
    })
}

function delAllCategory(selectedRowKeys: React.Key[]){
    return v1Request({
        url: '/api/v1/admin/taxonomy/category',
        method: 'DELETE',
        data: { ids: selectedRowKeys.map(Number) }
    })
}

function addCategory(data: newCategory){
    return v1Request({
        url: '/api/v1/admin/taxonomy/category',
        method: 'POST',
        data: {
            name: data.categoryTitle,
            color: data.color,
            path_name: data.pathName,
            introduce: data.introduce,
            icon: data.icon,
        }
    })
}

function updateCategory(update: newCategory, isEdit: number){
    return v1Request({
        url: `/api/v1/admin/taxonomy/category/${isEdit}`,
        method: 'PATCH',
        data: {
            name: update.categoryTitle,
            color: update.color,
            path_name: update.pathName,
            introduce: update.introduce,
            icon: update.icon,
        }
    })
}

export {getCategories,delCategory,delAllCategory,addCategory,updateCategory}
