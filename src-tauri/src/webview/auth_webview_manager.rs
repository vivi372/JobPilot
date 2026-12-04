//! 시스템 설정 내 소셜(카카오/네이버) 사전 세션 연동 전용 팝업 웹뷰(`social-auth-webview`) 관리 모듈.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tauri::webview::PageLoadEvent;
use tauri::{Emitter, Manager};

use crate::models::normalize_linked_social_provider;
use crate::repositories::{DbPool, SettingsRepository};
use crate::utils::error_util::{AppDomain, AppErrorResponse, UxTag};
use crate::webview::resolve_webview_profile_dir;

/// 소셜 사전 인증 전용 팝업 웹뷰의 고정 창 레이블.
pub const SOCIAL_AUTH_WEBVIEW_LABEL: &str = "social-auth-webview";

/// 소셜 제공자(`KAKAO` | `NAVER`)에 대응하는 로그인 시작 URL을 반환합니다.
pub fn resolve_social_auth_url(provider: &str, trace_id: &str) -> Result<(&'static str, &'static str), AppErrorResponse> {
    match normalize_linked_social_provider(provider).as_str() {
        "KAKAO" => Ok(("KAKAO", "https://accounts.kakao.com/login")),
        "NAVER" => Ok(("NAVER", "https://nid.naver.com/nidlogin.login")),
        _ => Err(AppErrorResponse::new(
            AppDomain::System,
            UxTag::Field,
            "INVALID_SOCIAL_PROVIDER",
            "지원하지 않는 소셜 연동 제공자입니다. KAKAO 또는 NAVER만 선택할 수 있습니다.",
            trace_id,
        )),
    }
}

/// 소셜 인증 웹뷰에서 로그인 완료 후 리다이렉트된 URL인지 판별합니다.
///
/// - 목적: 로그인/2차 인증 진행 중 URL은 제외하고, 로그인 완료 페이지(내 정보/홈 리다이렉트)에 도달했을 때만 true를 반환합니다.
pub fn is_social_auth_success_url(provider: &str, url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }

    match provider {
        "KAKAO" => {
            if lower.contains("accounts.kakao.com/weblogin/account/info") {
                return true;
            }
            // 로그인/회원가입/비밀번호 찾기/2단계 인증 경로가 아닌 accounts.kakao.com 홈 리다이렉트도 성공으로 간주합니다.
            if lower.starts_with("https://accounts.kakao.com/")
                && !lower.contains("/login")
                && !lower.contains("/weblogin/")
                && !lower.contains("/kakaotalk/")
                && !lower.contains("continue=")
            {
                return true;
            }
            false
        }
        "NAVER" => {
            if lower.contains("nid.naver.com/user2/help/myinfo") {
                return true;
            }
            // nidlogin 로그인 폼을 벗어나 네이버 메인(www.naver.com 등)으로 리다이렉트되면 성공으로 간주합니다.
            lower.starts_with("https://www.naver.com")
                || lower.starts_with("https://m.naver.com")
                || (lower.starts_with("https://nid.naver.com/")
                    && !lower.contains("nidlogin")
                    && !lower.contains("/login")
                    && !lower.contains("/oauth"))
        }
        _ => false,
    }
}

/// 소셜(카카오/네이버) 사전 로그인용 소형 웹뷰 창(`500x650`)을 열고, 로그인 완료 감지 시 자동 닫기 및 세션 연동을 완료합니다.
///
/// - 목적: 공고 웹뷰와 동일한 `webview_profile` 디렉터리를 공유해 사전 로그인 쿠키를 영구 보존합니다.
/// - 입력/인자:
///   - `app_handle`: Tauri 애플리케이션 핸들
///   - `db_pool`: SQLite 연결 풀 (`app_settings.linked_social_provider` 갱신용)
///   - `provider`: `"KAKAO"` 또는 `"NAVER"`
///   - `trace_id`: 분산 추적 식별자
/// - 반환값: 성공 시 `Ok(())`
/// - 에러: 잘못된 제공자(`SYS_FIELD_INVALID_SOCIAL_PROVIDER`) 또는 웹뷰 생성 실패(`SYS_ERROR_WEBVIEW_OPEN_FAILED`)
pub fn open_social_auth_webview_window(
    app_handle: &tauri::AppHandle,
    db_pool: DbPool,
    provider: &str,
    trace_id: &str,
) -> Result<(), AppErrorResponse> {
    let (normalized_provider, login_url) = resolve_social_auth_url(provider, trace_id)?;
    let parsed_url: tauri::Url = login_url.parse().map_err(|err| {
        AppErrorResponse::new(
            AppDomain::System,
            UxTag::Error,
            "INVALID_URL",
            format!("소셜 인증 URL 파싱에 실패했습니다: {err}"),
            trace_id,
        )
    })?;

    // 이미 인증 팝업이 열려 있으면 닫고 새로 열어 선택한 제공자 URL로 전환합니다.
    if let Some(existing) = app_handle.get_webview_window(SOCIAL_AUTH_WEBVIEW_LABEL) {
        let _ = existing.close();
    }

    let profile_dir = resolve_webview_profile_dir(app_handle, trace_id)?;
    let provider_label = if normalized_provider == "KAKAO" {
        "카카오"
    } else {
        "네이버"
    };
    let window_title = format!("[JobPilot] {provider_label} 계정 연동 로그인");

    let completed = Arc::new(AtomicBool::new(false));
    let app_for_event = app_handle.clone();
    let trace_for_event = trace_id.to_string();

    let builder = tauri::WebviewWindowBuilder::new(
        app_handle,
        SOCIAL_AUTH_WEBVIEW_LABEL,
        tauri::WebviewUrl::External(parsed_url),
    )
    .title(&window_title)
    .inner_size(500.0, 650.0)
    .resizable(false)
    .center()
    .data_directory(profile_dir)
    .on_page_load(move |window, payload| {
        if payload.event() != PageLoadEvent::Finished {
            return;
        }
        let current_url = payload.url().as_str();
        if !is_social_auth_success_url(normalized_provider, current_url) {
            return;
        }
        if completed.swap(true, Ordering::SeqCst) {
            return;
        }

        match SettingsRepository::update_linked_social_provider(
            &db_pool,
            normalized_provider,
            &trace_for_event,
        ) {
            Ok(saved_provider) => {
                tracing::info!(
                    trace_id = %trace_for_event,
                    provider = %saved_provider,
                    url = %current_url,
                    "소셜 사전 세션 연동을 완료하고 인증 팝업을 닫습니다."
                );
                let _ = app_for_event.emit(
                    "app://session-linked",
                    serde_json::json!({ "provider": saved_provider }),
                );
            }
            Err(err) => {
                tracing::error!(
                    trace_id = %trace_for_event,
                    error = %err,
                    "소셜 연동 상태 DB 저장에 실패했습니다."
                );
            }
        }

        let _ = window.close();
    });

    builder.build().map_err(|err| {
        AppErrorResponse::new(
            AppDomain::System,
            UxTag::Error,
            "WEBVIEW_OPEN_FAILED",
            format!("소셜 인증 팝업 웹뷰 생성에 실패했습니다: {err}"),
            trace_id,
        )
    })?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn social_auth_url_and_success_redirect_detection_work() {
        assert_eq!(
            resolve_social_auth_url("kakao", "t1").expect("카카오 URL 조회"),
            ("KAKAO", "https://accounts.kakao.com/login")
        );
        assert_eq!(
            resolve_social_auth_url("NAVER", "t2").expect("네이버 URL 조회"),
            ("NAVER", "https://nid.naver.com/nidlogin.login")
        );
        assert!(resolve_social_auth_url("NONE", "t3").is_err());

        assert!(is_social_auth_success_url(
            "KAKAO",
            "https://accounts.kakao.com/weblogin/account/info"
        ));
        assert!(!is_social_auth_success_url(
            "KAKAO",
            "https://accounts.kakao.com/login/?continue=https://www.saramin.co.kr"
        ));

        assert!(is_social_auth_success_url(
            "NAVER",
            "https://nid.naver.com/user2/help/myInfo?lang=ko_KR"
        ));
        assert!(is_social_auth_success_url("NAVER", "https://www.naver.com/"));
        assert!(!is_social_auth_success_url(
            "NAVER",
            "https://nid.naver.com/nidlogin.login"
        ));
    }
}
