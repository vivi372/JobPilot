//! 앱 전역 설정(`app_settings`) 조회 및 저장 Tauri IPC 커맨드 컨트롤러 모듈.

use serde::Deserialize;

use crate::models::{normalize_linked_social_provider, AppSettings};
use crate::repositories::{DbPool, SettingsRepository};
use crate::utils::error_util::AppErrorResponse;
use crate::utils::trace_util;
use crate::webview::auth_webview_manager::open_social_auth_webview_embedded;
use crate::webview::WebviewBounds;

/// 프론트엔드 `save_settings` IPC 호출 시 전달되는 전역 설정 저장 DTO.
#[derive(Debug, Clone, Deserialize)]
pub struct SaveSettingsPayload {
    /// 단일 행 기본 키(미전달 시 `1`로 보정).
    #[serde(default = "default_settings_id")]
    pub id: i64,
    /// Gemini API 키(미설정 시 `None`).
    pub gemini_api_key: Option<String>,
    /// 1차 하드 룰 필터 블랙리스트 키워드 목록.
    pub blacklist_keywords: Vec<String>,
    /// 전역 보유 기술 스택 및 활용 툴 목록.
    #[serde(default)]
    pub global_skills: Vec<String>,
    /// 선호 근무 지역 목록.
    pub preferred_locations: Vec<String>,
    /// 세션 유지 및 소셜 자동 재인증에 연동된 소셜 계정 제공자(`"NONE"` | `"KAKAO"` | `"NAVER"`).
    #[serde(default = "default_linked_social_provider")]
    pub linked_social_provider: String,
    /// 마지막 수정 시각(선택 사항).
    #[serde(default)]
    pub updated_at: Option<String>,
}

/// 전역 설정 단일 행 ID 기본값(`1`)을 반환한다.
fn default_settings_id() -> i64 {
    1
}

/// 연동 소셜 계정 기본값(`"NONE"`)을 반환한다.
fn default_linked_social_provider() -> String {
    "NONE".to_string()
}

/// 현재 앱 전역 설정(`app_settings`, `id = 1`)을 조회하는 Tauri IPC 커맨드입니다.
#[tauri::command(rename_all = "snake_case")]
#[tracing::instrument(skip(db_pool, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
pub fn get_settings(
    db_pool: tauri::State<'_, DbPool>,
    trace_id: Option<String>,
) -> Result<AppSettings, AppErrorResponse> {
    let resolved_trace_id = trace_util::resolve_trace_id(trace_id.as_deref());
    tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

    SettingsRepository::get_settings(&db_pool, &resolved_trace_id).map_err(AppErrorResponse::from)
}

/// 수정된 앱 전역 설정을 SQLite `app_settings` 테이블에 저장하는 Tauri IPC 커맨드입니다.
#[tauri::command(rename_all = "snake_case")]
#[tracing::instrument(skip(db_pool, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
pub fn save_settings(
    db_pool: tauri::State<'_, DbPool>,
    settings: SaveSettingsPayload,
    trace_id: Option<String>,
) -> Result<(), AppErrorResponse> {
    let resolved_trace_id = trace_util::resolve_trace_id(trace_id.as_deref());
    tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

    let model = AppSettings {
        id: if settings.id > 0 { settings.id } else { 1 },
        gemini_api_key: settings.gemini_api_key,
        blacklist_keywords: settings.blacklist_keywords,
        global_skills: settings.global_skills,
        preferred_locations: settings.preferred_locations,
        linked_social_provider: normalize_linked_social_provider(&settings.linked_social_provider),
        updated_at: settings.updated_at,
    };

    SettingsRepository::update_settings(&db_pool, &model, &resolved_trace_id)
        .map_err(AppErrorResponse::from)
}

/// 전역 보유 기술 스택 및 활용 툴(`app_settings.global_skills`)을 단독 저장하는 Tauri IPC 커맨드입니다.
#[tauri::command(rename_all = "snake_case")]
#[tracing::instrument(skip(db_pool, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
pub fn save_global_skills(
    db_pool: tauri::State<'_, DbPool>,
    global_skills: Vec<String>,
    trace_id: Option<String>,
) -> Result<Vec<String>, AppErrorResponse> {
    let resolved_trace_id = trace_util::resolve_trace_id(trace_id.as_deref());
    tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

    SettingsRepository::update_global_skills(&db_pool, &global_skills, &resolved_trace_id)
        .map_err(AppErrorResponse::from)
}

/// 카카오 또는 네이버 사전 세션 연동용 인앱 오버레이 웹뷰(`social-auth-webview`)를 여는 Tauri IPC 커맨드입니다.
#[tauri::command(rename_all = "snake_case")]
#[tracing::instrument(skip(app_handle, db_pool, bounds, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
pub async fn open_social_auth_webview(
    app_handle: tauri::AppHandle,
    db_pool: tauri::State<'_, DbPool>,
    provider: String,
    bounds: WebviewBounds,
    trace_id: Option<String>,
) -> Result<(), AppErrorResponse> {
    let resolved_trace_id = trace_util::resolve_trace_id(trace_id.as_deref());
    tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

    open_social_auth_webview_embedded(
        &app_handle,
        db_pool.inner().clone(),
        &provider,
        &bounds,
        &resolved_trace_id,
    )
}

/// 연동된 소셜 계정 세션을 해제(`"NONE"`으로 초기화)하는 Tauri IPC 커맨드입니다.
#[tauri::command(rename_all = "snake_case")]
#[tracing::instrument(skip(db_pool, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
pub fn unlink_social_session(
    db_pool: tauri::State<'_, DbPool>,
    trace_id: Option<String>,
) -> Result<(), AppErrorResponse> {
    let resolved_trace_id = trace_util::resolve_trace_id(trace_id.as_deref());
    tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

    SettingsRepository::update_linked_social_provider(&db_pool, "NONE", &resolved_trace_id)
        .map(|_| ())
        .map_err(AppErrorResponse::from)
}
