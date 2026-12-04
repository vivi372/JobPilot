//! 채용 공고 열람 및 지원용 좌우 분할 인앱 임베디드 웹뷰(`job-webview`) 관리 모듈.

use std::sync::atomic::{AtomicU64, Ordering};

use tauri::Manager;

use crate::utils::error_util::{AppDomain, AppErrorResponse, UxTag};
use crate::webview::injection_script::build_injection_script;
use crate::webview::{close_child_webview, resolve_webview_profile_dir, WebviewBounds};

/// 메인 창 우측 60% 스플릿 영역에 임베디드되는 공고 웹뷰의 고정 접두사.
pub const JOB_WEBVIEW_LABEL: &str = "job-webview";

/// 비동기 WebView2 close() 경합을 방지하기 위한 단조 증가 레이블 시퀀스.
static JOB_WEBVIEW_SEQ: AtomicU64 = AtomicU64::new(1);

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

/// 지정된 공고 URL을 메인 창(`main`) 내부 우측 스플릿 영역에 자식 웹뷰(`job-webview`)로 임베디드합니다.
///
/// - 목적: 별도 OS 창을 띄우지 않고 한 화면에서 공고 목록(좌 40%)과 공고 페이지(우 60%)를 동시에 탐색·지원합니다.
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

    let main_window = app_handle.get_window("main").ok_or_else(|| {
        AppErrorResponse::new(
            AppDomain::System,
            UxTag::Error,
            "MAIN_WINDOW_NOT_FOUND",
            "메인 애플리케이션 창을 찾을 수 없습니다.",
            trace_id,
        )
    })?;

    // 기존 공고 웹뷰들을 닫고, 비동기 close() 경합 없이 고유 레이블로 새 자식 웹뷰를 생성합니다.
    close_child_webview(app_handle, JOB_WEBVIEW_LABEL);
    let seq = JOB_WEBVIEW_SEQ.fetch_add(1, Ordering::Relaxed);
    let unique_label = format!("{JOB_WEBVIEW_LABEL}-{seq}");

    let profile_dir = resolve_webview_profile_dir(app_handle, trace_id)?;
    let init_script = build_injection_script(job_id, platform, resume_title, linked_social_provider);
    let (pos, size) = bounds.to_logical_rect();

    let builder = tauri::webview::WebviewBuilder::new(
        unique_label,
        tauri::WebviewUrl::External(parsed_url),
    )
    .data_directory(profile_dir)
    .initialization_script(&init_script);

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
