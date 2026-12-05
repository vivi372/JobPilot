//! 채용 공고 열람 및 지원용 좌우 분할 인앱 임베디드 웹뷰(`job-webview`) 관리 모듈.
//!
//! - 단일 WebView2 인스턴스(`job-webview`)를 앱 생명주기 동안 재사용(`show`/`hide`/`navigate`)하여
//!   공고 간 이동 및 닫기 후 재열람 시에도 로그인 세션·쿠키가 100% 유지되도록 보장합니다.

use std::sync::{Arc, Mutex, OnceLock};

use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{Manager, Rect};

use crate::utils::error_util::{AppDomain, AppErrorResponse, UxTag};
use crate::webview::injection_script::build_injection_script;
use crate::webview::{resolve_webview_profile_dir, WebviewBounds};

/// 메인 창 우측 60% 스플릿 영역에 임베디드되는 공고 웹뷰의 고정 레이블.
pub const JOB_WEBVIEW_LABEL: &str = "job-webview";

/// 현재 `job-webview`에 바인딩된 최신 공고·이력서·소셜 설정 상태.
#[derive(Debug, Clone)]
struct ActiveJobWebviewConfig {
    job_id: i64,
    platform: String,
    resume_title: Option<String>,
    linked_social_provider: String,
}

/// 전역 단일 `ActiveJobWebviewConfig` 저장소.
fn active_job_config_store() -> &'static Arc<Mutex<Option<ActiveJobWebviewConfig>>> {
    static STORE: OnceLock<Arc<Mutex<Option<ActiveJobWebviewConfig>>>> = OnceLock::new();
    STORE.get_or_init(|| Arc::new(Mutex::new(None)))
}

/// 공고 제목과 기업명을 기반으로 표시용 타이틀(`[JobPilot 지원] {company} - {title}`)을 생성합니다.
pub fn build_job_webview_title(company_name: &str, title: &str) -> String {
    let company = company_name.trim();
    let job_title = title.trim();
    if company.is_empty() && job_title.is_empty() {
        "[JobPilot 지원] 채용 공고".to_string()
    } else if company.is_empty() {
        format!("[JobPilot 지원] {job_title}")
    } else if job_title.is_empty() {
        format!("[JobPilot 지원] {company}")
    } else {
        format!("[JobPilot 지원] {company} - {job_title}")
    }
}

/// 지정된 공고 URL을 메인 창(`main`) 내부 우측 스플릿 영역에 자식 웹뷰(`job-webview`)로 표시합니다.
///
/// - 이미 `job-webview`가 생성되어 있으면 파괴하지 않고 좌표 동기화 + `show()` + `navigate()`로 재사용해
///   세션 쿠키가 절대 증발하지 않도록 유지합니다.
#[allow(clippy::too_many_arguments)]
pub fn open_job_webview_embedded(
    app_handle: &tauri::AppHandle,
    job_id: i64,
    url: &str,
    platform: &str,
    resume_title: Option<&str>,
    linked_social_provider: &str,
    bounds: &WebviewBounds,
    trace_id: &str,
) -> Result<(), AppErrorResponse> {
    let trimmed_url = url.trim();
    if !trimmed_url.starts_with("https://") && !trimmed_url.starts_with("http://") {
        return Err(AppErrorResponse::new(
            AppDomain::System,
            UxTag::Field,
            "INVALID_URL",
            "http 또는 https URL만 인앱 웹뷰로 열 수 있습니다.",
            trace_id,
        ));
    }

    let parsed_url: tauri::Url = trimmed_url.parse().map_err(|err| {
        AppErrorResponse::new(
            AppDomain::System,
            UxTag::Field,
            "INVALID_URL",
            format!("공고 URL 형식이 올바르지 않습니다: {err}"),
            trace_id,
        )
    })?;

    // 최신 공고·이력서·소셜 설정을 저장해 페이지 로드 완료 시마다 최신 스크립트가 주입되도록 합니다.
    if let Ok(mut guard) = active_job_config_store().lock() {
        *guard = Some(ActiveJobWebviewConfig {
            job_id,
            platform: platform.to_string(),
            resume_title: resume_title.map(str::to_string),
            linked_social_provider: linked_social_provider.to_string(),
        });
    }

    let (pos, size) = bounds.to_logical_rect();

    // 이미 생성된 단일 `job-webview`가 존재하면 파괴하지 않고 위치·표시·URL 이동만 수행합니다.
    if let Some(existing) = app_handle.get_webview(JOB_WEBVIEW_LABEL) {
        let _ = existing.set_bounds(Rect {
            position: pos.into(),
            size: size.into(),
        });
        let _ = existing.show();
        existing.navigate(parsed_url).map_err(|err| {
            AppErrorResponse::new(
                AppDomain::System,
                UxTag::Error,
                "WEBVIEW_NAVIGATE_FAILED",
                format!("인앱 스플릿 웹뷰 URL 이동에 실패했습니다: {err}"),
                trace_id,
            )
        })?;
        return Ok(());
    }

    let main_window = app_handle.get_window("main").ok_or_else(|| {
        AppErrorResponse::new(
            AppDomain::System,
            UxTag::Error,
            "MAIN_WINDOW_NOT_FOUND",
            "메인 애플리케이션 창을 찾을 수 없습니다.",
            trace_id,
        )
    })?;

    let profile_dir = resolve_webview_profile_dir(app_handle, trace_id)?;
    let app_for_new_window = app_handle.clone();
    let config_store_for_load = Arc::clone(active_job_config_store());

    let builder = tauri::webview::WebviewBuilder::new(
        JOB_WEBVIEW_LABEL,
        tauri::WebviewUrl::External(parsed_url),
    )
    .data_directory(profile_dir)
    .on_page_load(move |webview, payload| {
        if payload.event() != PageLoadEvent::Finished {
            return;
        }
        let Ok(guard) = config_store_for_load.lock() else {
            return;
        };
        if let Some(cfg) = guard.as_ref() {
            let script = build_injection_script(
                cfg.job_id,
                &cfg.platform,
                cfg.resume_title.as_deref(),
                &cfg.linked_social_provider,
            );
            let _ = webview.eval(&script);
        }
    })
    .on_new_window(move |url, _features| {
        let scheme = url.scheme();
        if scheme != "https" && scheme != "http" {
            return NewWindowResponse::Deny;
        }
        let lower_url = url.as_str().to_ascii_lowercase();
        let is_apply_popup = (lower_url.contains("jobkorea.co.kr")
            || lower_url.contains("saramin.co.kr"))
            && (lower_url.contains("onpass")
                || lower_url.contains("apply")
                || lower_url.contains("support"))
            && !lower_url.contains("/login")
            && !lower_url.contains("oauth")
            && !lower_url.contains("sign-in-with");

        if is_apply_popup {
            // 잡코리아/사람인 입사지원 팝업은 별도 창 대신 현재 스플릿 웹뷰 안에서 바로 열어
            // 동일 세션 쿠키와 이력서 자동 선택 스크립트가 그대로 동작하도록 처리합니다.
            let app_clone = app_for_new_window.clone();
            let target_url = url.clone();
            tauri::async_runtime::spawn(async move {
                if let Some(wv) = app_clone.get_webview(JOB_WEBVIEW_LABEL) {
                    let _ = wv.navigate(target_url);
                }
            });
            return NewWindowResponse::Deny;
        }

        // 소셜 OAuth 팝업(네이버/카카오)은 window.opener 유지를 위해 Allow로 엽니다.
        NewWindowResponse::Allow
    });

    main_window
        .add_child(builder, pos, size)
        .map_err(|err| {
            AppErrorResponse::new(
                AppDomain::System,
                UxTag::Error,
                "WEBVIEW_OPEN_FAILED",
                format!("인앱 스플릿 웹뷰 생성에 실패했습니다: {err}"),
                trace_id,
            )
        })?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_webview_title_formats_correctly() {
        assert_eq!(JOB_WEBVIEW_LABEL, "job-webview");
        assert_eq!(
            build_job_webview_title("테스트기업", "백엔드 개발자"),
            "[JobPilot 지원] 테스트기업 - 백엔드 개발자"
        );
    }
}
