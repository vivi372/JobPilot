//! 앱 전역 설정(`app_settings`) 조회 및 저장 Tauri IPC 커맨드 컨트롤러 모듈.

use serde::Deserialize;

use crate::models::AppSettings;
use crate::repositories::{DbPool, SettingsRepository};
use crate::utils::error_util::AppErrorResponse;
use crate::utils::trace_util;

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
    /// 선호 근무 지역 목록.
    pub preferred_locations: Vec<String>,
    /// 마지막 수정 시각(선택 사항).
    #[serde(default)]
    pub updated_at: Option<String>,
}

/// 전역 설정 단일 행 ID 기본값(`1`)을 반환한다.
fn default_settings_id() -> i64 {
    1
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
        preferred_locations: settings.preferred_locations,
        updated_at: settings.updated_at,
    };

    SettingsRepository::update_settings(&db_pool, &model, &resolved_trace_id)
        .map_err(AppErrorResponse::from)
}
