//! 채용 공고 열람 및 지원용 Tauri 인앱 웹뷰(`job-webview-{job_id}`) 창 생성·관리 모듈.

use tauri::Manager;

use crate::utils::error_util::{AppDomain, AppErrorResponse, UxTag};
use crate::webview::injection_script::build_injection_script;
use crate::webview::resolve_webview_profile_dir;

/// 공고 ID에 대응하는 Tauri 웹뷰 창 레이블(`job-webview-{job_id}`)을 생성합니다.
pub fn build_job_webview_label(job_id: i64) -> String {
    format!("job-webview-{job_id}")
}

/// 공고 제목과 기업명을 기반으로 인앱 웹뷰 창 타이틀(`[JobPilot 지원] {company} - {title}`)을 생성합니다.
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

/// 지정된 공고 URL을 영구 프로필(`webview_profile`)과 주입 스크립트가 바인딩된 Tauri 자식 웹뷰 창으로 엽니다.
///
/// - 목적: 외부 브라우저 없이 인앱 환경에서 30일 쿠키 연장·소셜 자동 재인증·이력서 자동 선택을 제공합니다.
/// - 입력/인자:
///   - `app_handle`: Tauri 애플리케이션 핸들
///   - `job_id`: SQLite 공고 ID
///   - `company_name`: 기업명
///   - `title`: 공고 제목
///   - `url`: 공고 상세 URL (`http`/`https`)
///   - `platform`: 플랫폼 식별자 (`"SARAMIN"` | `"JOBKOREA"` | `"INCRUIT"`)
///   - `resume_title`: 자동 선택할 이력서 제목 (선택)
///   - `linked_social_provider`: 연동된 소셜 계정 (`"NONE"` | `"KAKAO"` | `"NAVER"`)
///   - `trace_id`: 분산 추적 식별자
/// - 반환값: 성공 시 `Ok(())`
/// - 에러: URL 파싱 실패(`SYS_FIELD_INVALID_URL`) 또는 웹뷰 생성 실패(`SYS_ERROR_WEBVIEW_OPEN_FAILED`)
#[allow(clippy::too_many_arguments)]
pub fn open_job_webview_window(
    app_handle: &tauri::AppHandle,
    job_id: i64,
    company_name: &str,
    title: &str,
    url: &str,
    platform: &str,
    resume_title: Option<&str>,
    linked_social_provider: &str,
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

    let label = build_job_webview_label(job_id);
    // 이미 동일한 공고 웹뷰가 열려 있으면 새 창을 만들지 않고 포커스만 이동합니다.
    if let Some(existing) = app_handle.get_webview_window(&label) {
        let _ = existing.unminimize();
        let _ = existing.set_focus();
        return Ok(());
    }

    let profile_dir = resolve_webview_profile_dir(app_handle, trace_id)?;
    let window_title = build_job_webview_title(company_name, title);
    let init_script = build_injection_script(job_id, platform, resume_title, linked_social_provider);

    let builder = tauri::WebviewWindowBuilder::new(
        app_handle,
        &label,
        tauri::WebviewUrl::External(parsed_url),
    )
    .title(&window_title)
    .inner_size(1280.0, 860.0)
    .center()
    .data_directory(profile_dir)
    .initialization_script(&init_script);

    builder.build().map_err(|err| {
        AppErrorResponse::new(
            AppDomain::System,
            UxTag::Error,
            "WEBVIEW_OPEN_FAILED",
            format!("인앱 공고 웹뷰 창 생성에 실패했습니다: {err}"),
            trace_id,
        )
    })?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_webview_label_and_title_format_correctly() {
        assert_eq!(build_job_webview_label(105), "job-webview-105");
        assert_eq!(
            build_job_webview_title("테스트기업", "백엔드 개발자"),
            "[JobPilot 지원] 테스트기업 - 백엔드 개발자"
        );
    }
}
