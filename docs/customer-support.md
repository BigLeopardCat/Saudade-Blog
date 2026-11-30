# 博客客服（已停用）

博客不再注册客服中心、客服工作台、看板娘问题反馈或客服 API。停用保留已有咨询、工单、回复和助手运行状态。[0040](../scripts/migration/pg/0040_customer_support.sql) 和 [0041](../scripts/migration/pg/0041_lunima_support_turns.sql) 仍是数据库迁移历史的一部分。

已部署的站点应停用 `saudade-support.service`，让 Lunima 后台停止消费已排队的咨询。重新启用时需先恢复博客路由和界面，再启动工作进程。上线代理若单独拦截旧地址，也需恢复对应路由。

保留的处理逻辑可在独立 PostgreSQL 上使用 `TEST_PG_URL` 和测试专用 `JWT_SECRET` 运行 `cargo test --locked --test customer_support_pg` 验证。测试单独挂载客服接口，同时验证正常博客路由关闭客服入口。
