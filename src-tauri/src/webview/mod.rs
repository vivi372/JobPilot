//! Tauri v2 인앱 웹뷰(In-App Webview) 생성, 공유 프로필 바인딩, 주입 스크립트 및 소셜 사전 인증 관리 모듈.

use std::path::PathBuf;

use tauri::Manager;

use crate::utils::error_util::{AppDomain, AppErrorResponse, UxTag};

/// 소셜 사전 인증 전용 팝업 웹뷰 관리자 모듈.
pub mod auth_webview_manager;
/// 쿠키 30일 연장·소셜 Silent Refresh·이력서 자동 선택 통합 주입 스크립트 생성 모듈.
pub mod injection_script;
/// 채용 공고 열람 및 지원용 인앱 웹뷰 관리자 모듈.
pub mod job_webview_manager;

/// 공고 지원 웹뷰와 소셜 인증 웹뷰가 세션 쿠키를 공유하기 위해 사용하는 영구 WebView2 프로필 디렉터리를 반환합니다.
///
/// - 목적: `app_data_dir/webview_profile` 경로를 생성·보장하여 앱 재실행 및 창 간 이동 시 로그인 세션이 유지되도록 합니다.
/// - 입력/인자: `app_handle` - Tauri 애플리케이션 핸들, `trace_id` - 분산 추적 식별자
/// - 반환값: 영구 프로필 디렉터리 `PathBuf`
/// - 에러: 앱 데이터 경로 조회 또는 디렉터리 생성 실패 시 `SYS_ERROR_WEBVIEW_PROFILE_DIR` 반환
pub fn resolve_webview_profile_dir(
    app_handle: &tauri::AppHandle,
    trace_id: &str,
) -> Result<PathBuf, AppErrorResponse> {
    let app_data_dir = app_handle.path().app_data_dir().map_err(|err| {
        AppErrorResponse::new(
            AppDomain::System,
            UxTag::Error,
            "WEBVIEW_PROFILE_DIR",
            format!("애플리케이션 데이터 디렉터리 조회에 실패했습니다: {err}"),
            trace_id,
        )
    })?;

    let profile_dir = app_data_dir.join("webview_profile");
    std::fs::create_dir_all(&profile_dir).map_err(|err| {
        AppErrorResponse::new(
            AppDomain::System,
            UxTag::Error,
            "WEBVIEW_PROFILE_DIR",
            format!("웹뷰 프로필 디렉터리 생성에 실패했습니다: {err}"),
            trace_id,
        )
    })?;

    Ok(profile_dir)
}
