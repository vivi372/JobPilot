//! 시스템 설정 내 소셜(카카오/네이버) 사전 세션 연동 전용 인앱 오버레이 웹뷰(`social-auth-webview`) 관리 모듈.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use tauri::webview::PageLoadEvent;
use tauri::{Emitter, Manager};

use crate::models::normalize_linked_social_provider;
use crate::repositories::{DbPool, SettingsRepository};
use crate::utils::error_util::{AppDomain, AppErrorResponse, UxTag};
use crate::webview::{close_child_webview, resolve_webview_profile_dir, WebviewBounds};

/// 소셜 사전 인증 전용 인앱 오버레이 웹뷰의 고정 접두사.
pub const SOCIAL_AUTH_WEBVIEW_LABEL: &str = "social-auth-webview";

/// 비동기 WebView2 close() 경합을 방지하기 위한 단조 증가 레이블 시퀀스.
static SOCIAL_AUTH_SEQ: AtomicU64 = AtomicU64::new(1);

/// 소셜 제공자(`KAKAO` | `NAVER`)에 대응하는 로그인 시작 URL을 반환합니다.
pub fn resolve_social_auth_url(
    provider: &str,
    trace_id: &str,
) -> Result<(&'static str, &'static str), AppErrorResponse> {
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
            lower.starts_with("https://www.naver.com")
                || lower.starts_with("https://m.naver.com")
        }
        _ => false,
    }
}

/// 소셜(카카오/네이버) 사전 로그인용 자식 웹뷰를 메인 창 중앙 모달 오버레이 영역(`bounds`)에 임베디드합니다.
///
/// - 목적: 별도 OS 창 없이 앱 중앙 모달 위에 인증 웹뷰를 얹고, 로그인 완료 감지 시 자동 닫기 및 세션 연동을 완료합니다.
pub fn open_social_auth_webview_embedded(
    app_handle: &tauri::AppHandle,
    db_pool: DbPool,
    provider: &str,
    bounds: &WebviewBounds,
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

    let main_window = app_handle.get_window("main").ok_or_else(|| {
        AppErrorResponse::new(
            AppDomain::System,
            UxTag::Error,
            "MAIN_WINDOW_NOT_FOUND",
            "메인 애플리케이션 창을 찾을 수 없습니다.",
            trace_id,
        )
    })?;

    close_child_webview(app_handle, SOCIAL_AUTH_WEBVIEW_LABEL);
    let seq = SOCIAL_AUTH_SEQ.fetch_add(1, Ordering::Relaxed);
    let unique_label = format!("{SOCIAL_AUTH_WEBVIEW_LABEL}-{seq}");

    let profile_dir = resolve_webview_profile_dir(app_handle, trace_id)?;
    let (pos, size) = bounds.to_logical_rect();

    let completed = Arc::new(AtomicBool::new(false));
    let app_for_event = app_handle.clone();
    let trace_for_event = trace_id.to_string();

    let builder = tauri::webview::WebviewBuilder::new(
        unique_label,
        tauri::WebviewUrl::External(parsed_url),
    )
    .data_directory(profile_dir)
    .initialization_script(
        r#"(function () {
            function showAuthGuideToast() {
                if (!document.body || document.getElementById('jobpilot-auth-guide')) return;
                var toast = document.createElement('div');
                toast.id = 'jobpilot-auth-guide';
                toast.textContent = '세션 유지를 위해 QR·일회용 대신 일반 ID/비밀번호 로그인을 이용해 주세요.';
                toast.style.cssText = 'position:fixed;top:10px;left:50%;transform:translateX(-50%);z-index:2147483647;background:rgba(15,23,42,0.94);color:#7CEBFF;border:1px solid rgba(0,210,255,0.45);border-radius:10px;padding:8px 12px;font-size:12px;font-weight:600;box-shadow:0 8px 20px rgba(0,0,0,0.4);white-space:nowrap;pointer-events:none;';
                document.body.appendChild(toast);
            }
            function checkKeepLogin() {
                showAuthGuideToast();
                var selectors = ['#loginStay', 'input[name="nvlong"]', 'input[name="stay_signed_in"]', '#staySignedIn'];
                for (var i = 0; i < selectors.length; i++) {
                    var el = document.querySelector(selectors[i]);
                    if (!el) continue;
                    if (!el.checked && el.getAttribute('aria-checked') !== 'true') {
                        var label = el.id ? document.querySelector('label[for="' + el.id + '"]') : null;
                        if (label) { label.click(); } else { el.click(); }
                    }
                }
            }
            if (document.readyState === 'loading') {
                document.addEventListener('DOMContentLoaded', function () { setTimeout(checkKeepLogin, 250); }, { once: true });
            } else {
                setTimeout(checkKeepLogin, 250);
            }
        })();"#,
    )
    .on_page_load(move |webview, payload| {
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
                    "소셜 사전 세션 연동을 완료하고 인앱 오버레이 웹뷰를 닫습니다."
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

        // WebView2가 HttpOnly 인증 쿠키(NID_AUT/NID_SES 등)를 webview_profile 디스크에
        // 완전히 플러시할 수 있도록 1초 대기한 뒤 오버레이 웹뷰를 닫습니다.
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(1000)).await;
            let _ = webview.close();
        });
    });

    main_window
        .add_child(builder, pos, size)
        .map_err(|err| {
            AppErrorResponse::new(
                AppDomain::System,
                UxTag::Error,
                "WEBVIEW_OPEN_FAILED",
                format!("인앱 소셜 인증 웹뷰 생성에 실패했습니다: {err}"),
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
