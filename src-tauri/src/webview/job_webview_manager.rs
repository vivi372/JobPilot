//! 채용 공고 열람 및 지원용 좌우 분할 인앱 임베디드 웹뷰(`job-webview`) 관리 모듈.

use tauri::Manager;

use crate::utils::error_util::{AppDomain, AppErrorResponse, UxTag};
use crate::webview::injection_script::build_injection_script;
use crate::webview::{resolve_webview_profile_dir, WebviewBounds};

/// 메인 창 우측 60% 스플릿 영역에 임베디드되는 공고 웹뷰의 고정 레이블.
pub const JOB_WEBVIEW_LABEL: &str = "job-webview";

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

    // 다른 공고로 전환할 때 기존 자식 웹뷰를 닫고 새 공고용 initialization_script로 즉시 교체합니다.
    if let Some(existing) = app_handle.get_webview(JOB_WEBVIEW_LABEL) {
        let _ = existing.close();
    }

    let profile_dir = resolve_webview_profile_dir(app_handle, trace_id)?;
    let init_script = build_injection_script(job_id, platform, resume_title, linked_social_provider);
    let (pos, size) = bounds.to_logical_rect();

    let builder = tauri::webview::WebviewBuilder::new(
        JOB_WEBVIEW_LABEL,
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
