import {errMsg, ok} from "./ProfileMethods.tsx";
import {v1Request} from "./v1Adapter";
import type {DashboardTodo} from "../interface/DashboardType";

export {errMsg, ok};

interface V1TodoDto {
    id: number;
    text: string;
    done: boolean;
    due_date?: string | null;
}

function mapTodoRows(rows: V1TodoDto[] | undefined): DashboardTodo[] {
    return (Array.isArray(rows) ? rows : []).map((row) => ({
        text: row.text,
        done: row.done,
        date: row.due_date ?? null,
    }));
}

/** GET /api/v1/admin/todos：我的整份待办（按位次，服务端已排好） */
export function getTodos() {
    return v1Request<V1TodoDto[], DashboardTodo[]>({
        url: "/api/v1/admin/todos",
        method: "GET",
        params: {include_done: true, limit: 100},
        map: mapTodoRows,
    });
}

/** PUT /api/v1/admin/todos：整份覆盖待办，缺失项会被删除；提交前须合并其他写入渠道的最新结果。 */
export function saveTodos(todos: DashboardTodo[]) {
    return v1Request<V1TodoDto[], DashboardTodo[]>({
        url: "/api/v1/admin/todos",
        method: "PUT",
        data: {todos},
        map: mapTodoRows,
    });
}

