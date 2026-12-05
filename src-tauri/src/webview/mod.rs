//! Tauri v2 인앱 임베디드 웹뷰(Embedded Child Webview) 생성, 공유 프로필 바인딩, 좌표 동기화 및 소셜 사전 인증 관리 모듈.

use std::path::PathBuf;

use serde::Deserialize;
use tauri::{LogicalPosition, LogicalSize, Manager, Rect};

use crate::utils::error_util::{AppDomain, AppErrorResponse, UxTag};

/// 소셜 사전 인증 전용 인앱 오버레이 웹뷰 관리자 모듈.
pub mod auth_webview_manager;
/// 쿠키 30일 연장·비로그인 리다이렉트·소셜 Silent Refresh·이력서 자동 선택 통합 주입 스크립트 생성 모듈.
pub mod injection_script;
/// 채용 공고 열람 및 지원용 좌우 분할 인앱 웹뷰 관리자 모듈.
pub mod job_webview_manager;

/// 프론트엔드 DOM 컨테이너(`getBoundingClientRect`)로부터 전달받는 임베디드 웹뷰 논리 좌표 및 크기.
#[derive(Debug, Clone, Deserialize)]
pub struct WebviewBounds {
    /// 메인 창 좌상단 기준 논리 X 좌표(px)
    pub x: f64,
    /// 메인 창 좌상단 기준 논리 Y 좌표(px)
    pub y: f64,
    /// 웹뷰 너비(px)
    pub width: f64,
    /// 웹뷰 높이(px)
    pub height: f64,
}

impl WebviewBounds {
    /// 최소 크기(100x100) 및 음수 좌표를 안전하게 보정한 `(LogicalPosition, LogicalSize)`를 반환합니다.
    pub fn to_logical_rect(&self) -> (LogicalPosition<f64>, LogicalSize<f64>) {
        let x = if self.x.is_finite() { self.x.max(0.0) } else { 0.0 };
        let y = if self.y.is_finite() { self.y.max(0.0) } else { 0.0 };
        let width = if self.width.is_finite() {
            self.width.max(100.0)
        } else {
            600.0
        };
        let height = if self.height.is_finite() {
            self.height.max(100.0)
        } else {
            400.0
        };
        (LogicalPosition::new(x, y), LogicalSize::new(width, height))
    }
}

/// 공고 지원 웹뷰와 소셜 인증 웹뷰가 세션 쿠키를 공유하기 위해 사용하는 영구 WebView2 프로필 디렉터리를 반환합니다.
///
/// - 목적: `app_data_dir/webview_profile` 경로를 생성·보장하여 앱 재실행 및 웹뷰 간 이동 시 로그인 세션이 유지되도록 합니다.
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

/// 메인 창(`main`)에 임베디드된 자식 웹뷰(접두사 일치 포함)의 위치 및 크기를 실시간 동기화합니다.
pub fn update_child_webview_bounds(
    app_handle: &tauri::AppHandle,
    label_prefix: &str,
    bounds: &WebviewBounds,
    trace_id: &str,
) -> Result<(), AppErrorResponse> {
    let (pos, size) = bounds.to_logical_rect();
    for (label, webview) in app_handle.webviews() {
        if label == label_prefix || label.starts_with(&format!("{label_prefix}-")) {
            webview
                .set_bounds(Rect {
                    position: pos.into(),
                    size: size.into(),
                })
                .map_err(|err| {
                    AppErrorResponse::new(
                        AppDomain::System,
                        UxTag::Error,
                        "WEBVIEW_BOUNDS_FAILED",
                        format!("인앱 웹뷰 크기 동기화에 실패했습니다: {err}"),
                        trace_id,
                    )
                })?;
        }
    }
    Ok(())
}

/// 메인 창(`main`)에 임베디드된 자식 웹뷰를 숨기거나 닫습니다.
/// - `job-webview`는 세션·쿠키 유지를 위해 파괴(`close`)하지 않고 `hide()`로 숨겨 재사용합니다.
pub fn close_child_webview(app_handle: &tauri::AppHandle, label_prefix: &str) {
    for (label, webview) in app_handle.webviews() {
        if label == label_prefix || label.starts_with(&format!("{label_prefix}-")) {
            if label_prefix == "job-webview" {
                let _ = webview.hide();
            } else {
                let _ = webview.close();
            }
        }
    }
}
