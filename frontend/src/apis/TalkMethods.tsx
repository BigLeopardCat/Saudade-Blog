import http from "./axios.tsx";
import {v1Request} from "./v1Adapter";
import {Talk, updateTalk} from "../interface/TalkType";

function getTalkList(){
    return http({
        url: '/api/public/talk',
        method: "GET"
    })
}

function updateTalkById(data:updateTalk,isEdit: number){
    return v1Request({
        url: `/api/v1/admin/talks/${isEdit}`,
        method: "PATCH",
        data: { title: data.talkTitle, content: data.content }
    })
}

function delTalkById(id: number){
    return v1Request({
        url: '/api/v1/admin/talks',
        method: "DELETE",
        data: { ids: [id] }
    })
}

function createTalk(data:Talk){
    return v1Request({
        url: '/api/v1/admin/talks',
        method: "POST",
        data: { title: data.talkTitle, content: data.content }
    })
}

export {getTalkList,updateTalkById,delTalkById,createTalk}
