use axum::{
    extract::{Path, State},
    response::IntoResponse,
};
use std::sync::Arc;
use uuid::Uuid;

use crate::pkg::{
    auth::jwt::{AdminUser, AuthenticatedUser, OperatorUser},
    errors::AppError,
    response::BaseResponse,
    validation::ValidatedJson,
};
use super::{
    dto::{CreateProjectRequest, CreateServiceRequest},
    service::ProjectService,
};

pub async fn list_projects_handler(
    _user: AuthenticatedUser,
    State(service): State<Arc<ProjectService>>,
) -> Result<impl IntoResponse, AppError> {
    let projects = service.list_projects().await?;
    Ok(BaseResponse::success(projects, "Projects retrieved successfully"))
}

pub async fn create_project_handler(
    _operator: OperatorUser,
    State(service): State<Arc<ProjectService>>,
    ValidatedJson(payload): ValidatedJson<CreateProjectRequest>,
) -> Result<impl IntoResponse, AppError> {
    let project = service.create_project(payload).await?;
    Ok(BaseResponse::created(project, "Project created successfully"))
}

pub async fn get_project_handler(
    _user: AuthenticatedUser,
    State(service): State<Arc<ProjectService>>,
    Path(slug): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    let detail = service.get_project_detail(&slug).await?;
    Ok(BaseResponse::success(detail, "Project details retrieved"))
}

pub async fn delete_project_handler(
    _admin: AdminUser,
    State(service): State<Arc<ProjectService>>,
    Path(id_or_slug): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    let project_id = match Uuid::parse_str(&id_or_slug) {
        Ok(id) => id,
        Err(_) => service.get_project_by_slug(&id_or_slug).await?.id,
    };
    service.delete_project(project_id).await?;
    Ok(BaseResponse::success(true, "Project deleted successfully"))
}

pub async fn list_services_handler(
    _user: AuthenticatedUser,
    State(service): State<Arc<ProjectService>>,
    Path(project_id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    let services = service.list_services(project_id).await?;
    Ok(BaseResponse::success(services, "Services retrieved successfully"))
}

pub async fn create_service_handler(
    _operator: OperatorUser,
    State(service): State<Arc<ProjectService>>,
    Path(project_id): Path<Uuid>,
    ValidatedJson(payload): ValidatedJson<CreateServiceRequest>,
) -> Result<impl IntoResponse, AppError> {
    let svc = service.create_service(project_id, payload).await?;
    Ok(BaseResponse::created(svc, "Service created successfully"))
}

pub async fn delete_service_handler(
    _admin: AdminUser,
    State(service): State<Arc<ProjectService>>,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    service.delete_service(id).await?;
    Ok(BaseResponse::success(true, "Service deleted successfully"))
}
