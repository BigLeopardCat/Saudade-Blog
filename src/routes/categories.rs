use crate::entity::{category, note};
use crate::routes::AppState;
use crate::utils::ApiResponse;
use axum::{
    Json,
    extract::{Path, State},
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, QuerySelect, Set, sea_query::Expr,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Serialize)]
pub struct CategoryDto {
    #[serde(rename = "categoryKey")]
    pub category_key: i32,

    #[serde(rename = "categoryTitle")]
    pub category_title: String,

    #[serde(rename = "pathName")]
    pub path_name: String,

    pub introduce: String,
    pub icon: String,
    pub color: String,

    #[serde(rename = "noteCount")]
    pub note_count: i64,
}

#[derive(Deserialize)]
pub struct CreateCategoryRequest {
    #[serde(rename = "categoryTitle")]
    pub category_title: Option<String>,

    #[serde(rename = "pathName")]
    pub path_name: Option<String>,

    pub introduce: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
}

pub async fn list_categories(
    State(state): State<Arc<AppState>>,
) -> Json<ApiResponse<Vec<CategoryDto>>> {
    let categories = category::Entity::find()
        .all(&state.db)
        .await
        .unwrap_or_default();
    let counts: HashMap<i32, i64> = note::Entity::find()
        .select_only()
        .column(note::Column::CategoryId)
        .column_as(Expr::col(note::Column::Id).count(), "cnt")
        .filter(note::Column::DraftOf.is_null())
        .filter(note::Column::IsPublic.eq(true))
        .filter(
            sea_orm::Condition::any()
                .add(note::Column::Status.is_null())
                .add(note::Column::Status.eq("public")),
        )
        .filter(note::Column::CategoryId.is_not_null())
        .group_by(note::Column::CategoryId)
        .into_tuple::<(Option<i32>, i64)>()
        .all(&state.db)
        .await
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(cid, cnt)| cid.map(|id| (id, cnt)))
        .collect();

    let dtos = categories
        .into_iter()
        .map(|cat| {
            let count = counts.get(&cat.id).copied().unwrap_or(0);
            CategoryDto {
                category_key: cat.id,
                category_title: cat.name,
                path_name: cat.path_name.unwrap_or_default(),
                introduce: cat.introduce.unwrap_or_default(),
                icon: cat.icon.unwrap_or_default(),
                color: cat.color.unwrap_or_default(),
                note_count: count,
            }
        })
        .collect();

    Json(ApiResponse::success(dtos))
}

pub async fn create_category(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<CreateCategoryRequest>,
) -> Json<ApiResponse<String>> {
    let name = payload
        .category_title
        .unwrap_or_else(|| "New Category".to_string());

    let new_cat = category::ActiveModel {
        name: Set(name),
        path_name: Set(payload.path_name),
        introduce: Set(payload.introduce),
        icon: Set(payload.icon),
        color: Set(payload.color),
        ..Default::default()
    };

    match new_cat.insert(&state.db).await {
        Ok(_) => Json(ApiResponse::success("Category created".to_string())),
        Err(e) => crate::routes::db_error("分类写入", &e),
    }
}

pub async fn update_category(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i32>,
    Json(payload): Json<CreateCategoryRequest>,
) -> Json<ApiResponse<String>> {
    let cat = category::Entity::find_by_id(id)
        .one(&state.db)
        .await
        .unwrap_or(None);
    if let Some(c) = cat {
        let mut active: category::ActiveModel = c.into();

        if let Some(ref v) = payload.category_title
            && !v.is_empty()
        {
            active.name = Set(v.clone());
        }

        if let Some(ref v) = payload.path_name
            && !v.is_empty()
        {
            active.path_name = Set(Some(v.clone()));
        }

        if let Some(ref v) = payload.introduce
            && !v.is_empty()
        {
            active.introduce = Set(Some(v.clone()));
        }

        if let Some(ref v) = payload.icon
            && !v.is_empty()
        {
            active.icon = Set(Some(v.clone()));
        }

        if let Some(ref v) = payload.color
            && !v.is_empty()
        {
            active.color = Set(Some(v.clone()));
        }

        match active.update(&state.db).await {
            Ok(_) => Json(ApiResponse::success("Updated".to_string())),
            Err(e) => crate::routes::db_error("分类写入", &e),
        }
    } else {
        Json(ApiResponse::error("Not found"))
    }
}

pub async fn delete_category(
    State(state): State<Arc<AppState>>,
    Json(keys): Json<Vec<i32>>,
) -> Json<ApiResponse<String>> {
    match category::Entity::delete_many()
        .filter(category::Column::Id.is_in(keys))
        .exec(&state.db)
        .await
    {
        Ok(_) => Json(ApiResponse::success("Deleted".to_string())),
        Err(e) => crate::routes::db_error("分类写入", &e),
    }
}
