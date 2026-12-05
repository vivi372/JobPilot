//! 채용 공고 조회, 크롤링/랭킹 실행, 지원 세션 열기 및 상태 변경 Tauri IPC 커맨드 컨트롤러 모듈.

use std::str::FromStr;

use tauri_plugin_opener::OpenerExt;

use crate::models::{ActiveJobSession, CrawlAndRankSummary, JobPosting, JobStatus};
use crate::repositories::{DbPool, JobRepository, ProfileRepository, SettingsRepository};
use crate::services::{CrawlService, SessionService};
use crate::utils::error_util::{AppDomain, AppErrorResponse, UxTag};
use crate::utils::trace_util;
use crate::webview::job_webview_manager::open_job_webview_embedded;
use crate::webview::{close_child_webview, update_child_webview_bounds, WebviewBounds};

/// 특정 직무 프로필의 수집된 공고 목록을 플랫폼·상태 필터 및 정렬 기준에 따라 조회하는 Tauri IPC 커맨드입니다.
#[tauri::command(rename_all = "snake_case")]
#[tracing::instrument(skip(db_pool, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
pub fn get_job_postings(
    db_pool: tauri::State<'_, DbPool>,
    profile_id: Option<i64>,
    platform: Option<String>,
    status: Option<String>,
    order_by: Option<String>,
    trace_id: Option<String>,
) -> Result<Vec<JobPosting>, AppErrorResponse> {
    let resolved_trace_id = trace_util::resolve_trace_id(trace_id.as_deref());
    tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

    let platform_filter = platform
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty() && *value != "ALL");

    let status_filter = match status
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty() && *value != "ALL")
    {
        Some(raw) => Some(JobStatus::from_str(raw).map_err(|err| {
            AppErrorResponse::new(
                AppDomain::Job,
                UxTag::Field,
                "INVALID_STATUS",
                err,
                &resolved_trace_id,
            )
        })?),
        None => None,
    };

    JobRepository::get_job_postings(
        &db_pool,
        profile_id,
        platform_filter,
        status_filter,
        order_by.as_deref(),
        &resolved_trace_id,
    )
    .map_err(AppErrorResponse::from)
}

/// 모든 직무 프로필별 유효 공고 수(`INCRUIT` 및 `PASS` 제외)를 조회하는 Tauri IPC 커맨드입니다.
#[tauri::command(rename_all = "snake_case")]
#[tracing::instrument(skip(db_pool, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
pub fn get_profile_job_counts(
    db_pool: tauri::State<'_, DbPool>,
    trace_id: Option<String>,
) -> Result<std::collections::HashMap<i64, usize>, AppErrorResponse> {
    let resolved_trace_id = trace_util::resolve_trace_id(trace_id.as_deref());
    tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

    JobRepository::get_profile_job_counts(&db_pool, &resolved_trace_id)
        .map_err(AppErrorResponse::from)
}

/// 지정한 직무 프로필의 미열람(`NEW`) 공고만 일괄 삭제하는 Tauri IPC 커맨드입니다.
#[tauri::command(rename_all = "snake_case")]
#[tracing::instrument(skip(db_pool, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
pub fn clear_new_jobs_for_profile(
    db_pool: tauri::State<'_, DbPool>,
    profile_id: i64,
    trace_id: Option<String>,
) -> Result<usize, AppErrorResponse> {
    let resolved_trace_id = trace_util::resolve_trace_id(trace_id.as_deref());
    tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

    if profile_id <= 0 {
        return Err(AppErrorResponse::new(
            AppDomain::Job,
            UxTag::Field,
            "INVALID_PROFILE_ID",
            "유효하지 않은 직무 프로필 ID입니다.",
            &resolved_trace_id,
        ));
    }

    JobRepository::clear_new_jobs_for_profile(&db_pool, profile_id, &resolved_trace_id)
        .map_err(AppErrorResponse::from)
}

/// 지정된 직무 프로필 기준으로 3사 채용 공고 수집·필터·RRF 랭킹 파이프라인을 실행하는 Tauri IPC 커맨드입니다.
#[tauri::command(rename_all = "snake_case")]
#[tracing::instrument(skip(crawl_service, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
pub async fn crawl_jobs(
    crawl_service: tauri::State<'_, CrawlService>,
    profile_id: i64,
    trace_id: Option<String>,
) -> Result<CrawlAndRankSummary, AppErrorResponse> {
    let resolved_trace_id = trace_util::resolve_trace_id(trace_id.as_deref());
    tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

    crawl_service
        .execute_crawl_and_rank(profile_id, &resolved_trace_id)
        .await
        .map_err(AppErrorResponse::from)
}

/// 선택한 공고를 Axum 활성 지원 세션에 등록하고, 상태를 `VIEWED`로 갱신한 뒤 기본 브라우저로 공고 URL을 여는 Tauri IPC 커맨드입니다.
#[tauri::command(rename_all = "snake_case")]
#[tracing::instrument(skip(app_handle, db_pool, session_service, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
pub async fn open_job_for_apply(
    app_handle: tauri::AppHandle,
    db_pool: tauri::State<'_, DbPool>,
    session_service: tauri::State<'_, SessionService>,
    job_id: i64,
    trace_id: Option<String>,
) -> Result<(), AppErrorResponse> {
    let resolved_trace_id = trace_util::resolve_trace_id(trace_id.as_deref());
    tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

    let job = JobRepository::get_job_by_id_or_not_found(&db_pool, job_id, &resolved_trace_id)
        .map_err(AppErrorResponse::from)?;

    let profile = match job.profile_id {
        Some(pid) => ProfileRepository::get_profile_by_id(&db_pool, pid, &resolved_trace_id)
            .map_err(AppErrorResponse::from)?,
        None => None,
    };

    let target_resume_title = profile.as_ref().and_then(|prof| match job.platform.as_str() {
        "SARAMIN" => prof.saramin_resume_title.clone(),
        "JOBKOREA" => prof.jobkorea_resume_title.clone(),
        "INCRUIT" => prof.incruit_resume_title.clone(),
        _ => None,
    });

    let session = ActiveJobSession {
        has_active_job: true,
        job_id: job.id,
        platform: Some(job.platform.clone()),
        external_id: Some(job.external_id.clone()),
        company_name: Some(job.company_name.clone()),
        target_resume_title,
        portfolio_url: profile.map(|prof| prof.portfolio_url),
    };
    session_service.set_active_job(session).await;

    if job.status == JobStatus::NEW {
        JobRepository::update_job_status(
            &db_pool,
            job_id,
            JobStatus::VIEWED,
            None,
            &resolved_trace_id,
        )
        .map_err(AppErrorResponse::from)?;
    }

    app_handle
        .opener()
        .open_url(&job.detail_url, None::<&str>)
        .map_err(|err| {
            AppErrorResponse::new(
                AppDomain::System,
                UxTag::Error,
                "OPEN_BROWSER_FAILED",
                format!("공고 브라우저 열기에 실패했습니다: {err}"),
                &resolved_trace_id,
            )
        })?;

    Ok(())
}

/// 선택한 공고를 메인 창 우측 60% 스플릿 영역의 인앱 임베디드 웹뷰(`job-webview`)로 열고, 상태를 `VIEWED`로 갱신하며 스크립트를 주입하는 Tauri IPC 커맨드입니다.
#[tauri::command(rename_all = "snake_case")]
#[tracing::instrument(skip(app_handle, db_pool, bounds, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
pub async fn open_job_webview(
    app_handle: tauri::AppHandle,
    db_pool: tauri::State<'_, DbPool>,
    job_id: i64,
    url: String,
    resume_title: Option<String>,
    bounds: WebviewBounds,
    trace_id: Option<String>,
) -> Result<(), AppErrorResponse> {
    let resolved_trace_id = trace_util::resolve_trace_id(trace_id.as_deref());
    tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

    let job = JobRepository::get_job_by_id_or_not_found(&db_pool, job_id, &resolved_trace_id)
        .map_err(AppErrorResponse::from)?;

    let explicit_resume = resume_title
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);

    let resolved_resume = match explicit_resume {
        Some(title) => Some(title),
        None => match job.profile_id {
            Some(pid) => ProfileRepository::get_profile_by_id(&db_pool, pid, &resolved_trace_id)
                .map_err(AppErrorResponse::from)?
                .and_then(|prof| match job.platform.as_str() {
                    "SARAMIN" => prof.saramin_resume_title,
                    "JOBKOREA" => prof.jobkorea_resume_title,
                    "INCRUIT" => prof.incruit_resume_title,
                    _ => None,
                }),
            None => None,
        },
    };

    let linked_social_provider = SettingsRepository::get_settings(&db_pool, &resolved_trace_id)
        .map(|settings| settings.linked_social_provider)
        .unwrap_or_else(|_| "NONE".to_string());

    if job.status == JobStatus::NEW {
        JobRepository::update_job_status(
            &db_pool,
            job_id,
            JobStatus::VIEWED,
            None,
            &resolved_trace_id,
        )
        .map_err(AppErrorResponse::from)?;
    }

    let target_url = if url.trim().is_empty() {
        job.detail_url.as_str()
    } else {
        url.trim()
    };

    open_job_webview_embedded(
        &app_handle,
        job_id,
        target_url,
        &job.platform,
        resolved_resume.as_deref(),
        &linked_social_provider,
        &bounds,
        &resolved_trace_id,
    )
}

/// 메인 창에 임베디드된 자식 웹뷰(`job-webview` 또는 `social-auth-webview`)의 위치·크기를 실시간 동기화합니다.
#[tauri::command(rename_all = "snake_case")]
pub async fn update_webview_bounds(
    app_handle: tauri::AppHandle,
    label: String,
    bounds: WebviewBounds,
    trace_id: Option<String>,
) -> Result<(), AppErrorResponse> {
    let resolved_trace_id = trace_util::resolve_trace_id(trace_id.as_deref());
    update_child_webview_bounds(&app_handle, label.trim(), &bounds, &resolved_trace_id)
}

/// 메인 창에 임베디드된 자식 웹뷰(`job-webview` 또는 `social-auth-webview`)를 닫습니다.
#[tauri::command(rename_all = "snake_case")]
pub async fn close_webview(app_handle: tauri::AppHandle, label: String) -> Result<(), AppErrorResponse> {
    close_child_webview(&app_handle, label.trim());
    Ok(())
}

/// 특정 공고의 지원 진행 상태(`NEW`, `VIEWED`, `APPLIED`, `PASS`)를 수동 변경하는 Tauri IPC 커맨드입니다.
#[tauri::command(rename_all = "snake_case")]
#[tracing::instrument(skip(db_pool, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
pub fn update_job_status(
    db_pool: tauri::State<'_, DbPool>,
    job_id: i64,
    status: String,
    trace_id: Option<String>,
) -> Result<(), AppErrorResponse> {
    let resolved_trace_id = trace_util::resolve_trace_id(trace_id.as_deref());
    tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

    let parsed_status = JobStatus::from_str(status.trim()).map_err(|err| {
        AppErrorResponse::new(
            AppDomain::Job,
            UxTag::Field,
            "INVALID_STATUS",
            err,
            &resolved_trace_id,
        )
    })?;

    JobRepository::update_job_status(&db_pool, job_id, parsed_status, None, &resolved_trace_id)
        .map_err(AppErrorResponse::from)
}

/// 지원 세션 등록이나 상태 변경 없이 공고 상세 URL만 기본 브라우저로 여는 Tauri IPC 커맨드입니다.
#[tauri::command(rename_all = "snake_case")]
#[tracing::instrument(skip(app_handle, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
pub fn open_external_url(
    app_handle: tauri::AppHandle,
    url: String,
    trace_id: Option<String>,
) -> Result<(), AppErrorResponse> {
    let resolved_trace_id = trace_util::resolve_trace_id(trace_id.as_deref());
    tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

    let trimmed = url.trim();
    if !trimmed.starts_with("https://") && !trimmed.starts_with("http://") {
        return Err(AppErrorResponse::new(
            AppDomain::System,
            UxTag::Field,
            "INVALID_URL",
            "http 또는 https URL만 외부 브라우저로 열 수 있습니다.",
            &resolved_trace_id,
        ));
    }

    if let Err(err) = app_handle.opener().open_url(trimmed, None::<&str>) {
        #[cfg(target_os = "windows")]
        {
            if std::process::Command::new("cmd")
                .args(["/C", "start", "", trimmed])
                .spawn()
                .is_ok()
            {
                return Ok(());
            }
        }
        return Err(AppErrorResponse::new(
            AppDomain::System,
            UxTag::Error,
            "OPEN_BROWSER_FAILED",
            format!("외부 브라우저 열기에 실패했습니다: {err}"),
            &resolved_trace_id,
        ));
    }

    Ok(())
}
