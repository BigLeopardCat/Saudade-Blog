/** GET / PUT /api/protected/todos 的单行 */
export interface DashboardTodo {
    text: string;
    done: boolean;
    date?: string | null;
}
