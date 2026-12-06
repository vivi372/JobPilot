//! 직무 프로필 및 AI 검색어 증강 관련 Tauri IPC 커맨드 진입점 컨트롤러 모듈.
//!
//! - 목적: 요청 페이로드의 필수 입력 검증, 분산 추적 식별자(`trace_id`) 스팬 바인딩 및 `LlmService` 위임과 표준 응답 변환만 담당하며, 직접적인 SQL 쿼리나 HTTP 호출을 수행하지 않습니다.

use crate::models::{CareerFilter, GenerateKeywordsRequest, JobProfile, SaveProfileResult};
use crate::repositories::{DbPool, ProfileRepository, SettingsRepository};
use crate::services::LlmService;
use crate::utils::error_util::{AppDomain, AppErrorResponse, UxTag};
use crate::utils::trace_util;

/// 직무명과 기술 스택으로 3~5개의 검색 키워드를 생성하는 테스트 가능한 내부 컨트롤러 핸들러입니다.
///
/// - 목적: Tauri `State` 래퍼 없이도 컨트롤러의 `trace_id` 해석·스팬 기록, 직무명 공백 검증(`PROFILE_FIELD_EMPTY_NAME`), 서비스 위임 및 에러 변환 전체 흐름을 검증할 수 있도록 분리합니다.
/// - 입력/인자:
///   - `db_pool` - `app_settings` 조회용 공유 SQLite 연결 풀 참조
///   - `llm_service` - Gemini REST API 호출 및 폴백 처리를 담당하는 `LlmService` 참조
///   - `request` - 목표 직무명(`profile_name`)과 기술 스택(`tech_tags`)을 담은 요청 DTO
///   - `trace_id` - 프론트엔드 또는 호출자가 전달한 선택적 추적 식별자(`None` 또는 공백 시 UUID v4 자동 발급)
/// - 반환값: 정상 시 정제·중복 제거·수량 보정(3~5개)된 검색 키워드 목록(`Ok(Vec<String>)`)
/// - 에러:
///   - 직무명이 비어 있거나 공백뿐인 경우 `PROFILE_FIELD_EMPTY_NAME`
///   - 하위 DB·네트워크·인증(401/403)·한도(429)·파싱 실패 시 표준화된 `AppErrorResponse`
#[tracing::instrument(skip(db_pool, llm_service, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
pub(crate) async fn handle_generate_search_keywords(
    db_pool: &DbPool,
    llm_service: &LlmService,
    request: GenerateKeywordsRequest,
    trace_id: Option<String>,
) -> Result<Vec<String>, AppErrorResponse> {
    // 전달된 trace_id가 없거나 공백이면 새 UUID v4를 발급하고 현재 tracing 스팬에 즉시 바인딩합니다.
    let resolved_trace_id = trace_util::resolve_trace_id(trace_id.as_deref());
    tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

    // 컨트롤러 경계에서 직무명 공백 여부를 우선 검사해 불필요한 DB/HTTP 호출 없이 FIELD 에러를 즉시 반환합니다.
    let trimmed_profile_name = request.profile_name.trim();
    if trimmed_profile_name.is_empty() {
        return Err(AppErrorResponse::new(
            AppDomain::Profile,
            UxTag::Field,
            "EMPTY_NAME",
            "직무 프로필 이름은 비어 있을 수 없습니다.",
            &resolved_trace_id,
        ));
    }

    tracing::info!(
        profile_name = %trimmed_profile_name,
        tech_tag_count = request.tech_tags.len(),
        "AI 검색어 추천 요청을 LlmService로 위임합니다."
    );

    // 실제 API 키 조회, Gemini HTTP 호출, 파싱 및 폴백 처리는 서비스 계층에 위임하고 AppError를 IPC 응답으로 변환합니다.
    llm_service
        .generate_search_keywords(db_pool, &request, &resolved_trace_id)
        .await
        .map_err(AppErrorResponse::from)
}

/// 사용자의 직무 프로필을 기반으로 AI 추천 검색 키워드(3~5개)를 생성하는 Tauri IPC 커맨드입니다.
///
/// - 목적: 프론트엔드 `[AI 검색어 추천]` 동작 시 Tauri 관리 상태(`DbPool`, `LlmService`)를 주입받아 내부 핸들러(`handle_generate_search_keywords`)로 요청을 전달합니다.
/// - 입력/인자:
///   - `db_pool` - Tauri 상태에 등록된 공유 SQLite 연결 풀(`DbPool`)
///   - `llm_service` - Tauri 상태에 등록된 `LlmService` 인스턴스
///   - `request` - 목표 직무명(`profile_name`)과 기술 스택(`tech_tags`) DTO
///   - `trace_id` - 프론트엔드가 전달한 선택적 분산 추적 식별자(`x-trace-id`)
/// - 반환값: 정상 시 3~5개의 검색 키워드 문자열 배열(`Ok(Vec<String>)`)
/// - 에러: 입력 검증 실패(`PROFILE_FIELD_EMPTY_NAME`) 또는 서비스 계층 오류 시 표준화된 `AppErrorResponse`
#[tauri::command]
#[tracing::instrument(skip(db_pool, llm_service, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
pub async fn generate_search_keywords(
    db_pool: tauri::State<'_, DbPool>,
    llm_service: tauri::State<'_, LlmService>,
    request: GenerateKeywordsRequest,
    trace_id: Option<String>,
) -> Result<Vec<String>, AppErrorResponse> {
    // Tauri 커맨드 스팬 자체의 ret/err 로그에도 동일한 trace_id가 출력되도록 먼저 해석해 바인딩합니다.
    let resolved_trace_id = trace_util::resolve_trace_id(trace_id.as_deref());
    tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

    handle_generate_search_keywords(&db_pool, &llm_service, request, Some(resolved_trace_id)).await
}

/// 저장된 모든 활성 직무 프로필 목록을 조회하는 Tauri IPC 커맨드입니다.
#[tauri::command(rename_all = "snake_case")]
#[tracing::instrument(skip(db_pool, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
pub fn get_profiles(
    db_pool: tauri::State<'_, DbPool>,
    trace_id: Option<String>,
) -> Result<Vec<JobProfile>, AppErrorResponse> {
    let resolved_trace_id = trace_util::resolve_trace_id(trace_id.as_deref());
    tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

    ProfileRepository::get_all_active_profiles(&db_pool, &resolved_trace_id)
        .map_err(AppErrorResponse::from)
}

/// 직무 프로필을 신규 생성하거나 기존 프로필을 수정 저장하고, Gemini(또는 폴백) 직무 분석 결과를 함께 반환하는 Tauri IPC 커맨드입니다.
#[allow(clippy::too_many_arguments)]
#[tauri::command(rename_all = "snake_case")]
#[tracing::instrument(skip(db_pool, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
pub async fn save_profile(
    db_pool: tauri::State<'_, DbPool>,
    id: Option<i64>,
    profile_name: String,
    portfolio_url: String,
    tech_tags: Vec<String>,
    search_keywords: Vec<String>,
    blacklist_keywords: Option<Vec<String>>,
    saramin_resume_title: Option<String>,
    jobkorea_resume_title: Option<String>,
    incruit_resume_title: Option<String>,
    career_filter: Option<CareerFilter>,
    requires_tech_stack: Option<bool>,
    is_active: Option<bool>,
    trace_id: Option<String>,
) -> Result<SaveProfileResult, AppErrorResponse> {
    let resolved_trace_id = trace_util::resolve_trace_id(trace_id.as_deref());
    tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

    let trimmed_name = profile_name.trim().to_string();
    if trimmed_name.is_empty() {
        return Err(AppErrorResponse::new(
            AppDomain::Profile,
            UxTag::Field,
            "EMPTY_NAME",
            "직무 프로필 이름은 비어 있을 수 없습니다.",
            &resolved_trace_id,
        ));
    }

    let settings = SettingsRepository::get_settings(&db_pool, &resolved_trace_id)
        .map_err(AppErrorResponse::from)?;
    let expansion = LlmService::new()
        .map_err(AppErrorResponse::from)?
        .expand_job_profile(
            &db_pool,
            &trimmed_name,
            &settings.global_skills,
            &resolved_trace_id,
        )
        .await
        .map_err(AppErrorResponse::from)?;

    let resolved_requires_tech_stack = requires_tech_stack.unwrap_or(expansion.requires_tech_stack);
    let profile_model = JobProfile {
        id,
        profile_name: trimmed_name,
        portfolio_url: portfolio_url.trim().to_string(),
        tech_tags,
        search_keywords,
        blacklist_keywords: blacklist_keywords.unwrap_or_default(),
        saramin_resume_title,
        jobkorea_resume_title,
        incruit_resume_title,
        career_filter: career_filter.unwrap_or_default(),
        requires_tech_stack: resolved_requires_tech_stack,
        is_active: is_active.unwrap_or(true),
        created_at: None,
        updated_at: None,
    };

    let saved_id = match id.filter(|value| *value > 0) {
        Some(existing_id) => {
            ProfileRepository::update_profile(&db_pool, &profile_model, &resolved_trace_id)
                .map_err(AppErrorResponse::from)?;
            existing_id
        }
        None => ProfileRepository::create_profile(&db_pool, &profile_model, &resolved_trace_id)
            .map_err(AppErrorResponse::from)?,
    };

    let saved_profile =
        ProfileRepository::get_profile_by_id_or_not_found(&db_pool, saved_id, &resolved_trace_id)
            .map_err(AppErrorResponse::from)?;

    Ok(SaveProfileResult {
        profile: saved_profile,
        expansion,
    })
}

/// 등록된 직무 프로필 이름 목록을 기반으로 Gemini LLM에게 기피 키워드(5~7개) 추천을 요청하는 Tauri IPC 커맨드입니다.
#[tauri::command(rename_all = "snake_case")]
#[tracing::instrument(skip(db_pool, llm_service, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
pub async fn recommend_blacklist_keywords(
    db_pool: tauri::State<'_, DbPool>,
    llm_service: tauri::State<'_, LlmService>,
    profile_names: Vec<String>,
    trace_id: Option<String>,
) -> Result<Vec<String>, AppErrorResponse> {
    let resolved_trace_id = trace_util::resolve_trace_id(trace_id.as_deref());
    tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

    llm_service
        .recommend_blacklist_keywords(&db_pool, &profile_names, &resolved_trace_id)
        .await
        .map_err(AppErrorResponse::from)
}

/// 지정한 `profile_id`의 직무 프로필을 삭제하는 Tauri IPC 커맨드입니다.
#[tauri::command(rename_all = "snake_case")]
#[tracing::instrument(skip(db_pool, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
pub async fn delete_profile(
    db_pool: tauri::State<'_, DbPool>,
    profile_id: i64,
    trace_id: Option<String>,
) -> Result<(), AppErrorResponse> {
    let resolved_trace_id = trace_util::resolve_trace_id(trace_id.as_deref());
    tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

    ProfileRepository::delete_profile(&db_pool, profile_id, &resolved_trace_id)
        .map_err(AppErrorResponse::from)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use axum::extract::State;
    use axum::http::StatusCode;
    use axum::routing::post;
    use axum::{Json, Router};
    use serde_json::json;
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::EnvFilter;

    use super::*;
    use crate::repositories::{open_in_memory_pool, SettingsRepository};

    /// 컨트롤러 테스트 중 `tracing` 로그 출력을 메모리 버퍼에 캡처하기 위한 공유 라이터.
    #[derive(Clone)]
    struct TestLogBuffer(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for TestLogBuffer {
        /// 바이트 슬라이스를 공유 테스트 버퍼에 기록합니다.
        ///
        /// - 목적: 컨트롤러 본문 로그와 `ret`/`err` 종료 로그에 `trace_id`가 바인딩되었는지 메모리에서 검증합니다.
        /// - 입력/인자: `buf` - 기록할 UTF-8 바이트 슬라이스
        /// - 반환값: 기록된 바이트 길이
        /// - 에러: 뮤텍스 잠금 실패 시 패닉
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .expect("테스트 로그 버퍼 잠금 실패")
                .extend_from_slice(buf);
            Ok(buf.len())
        }

        /// 버퍼 플러시를 수행합니다.
        ///
        /// - 목적: `std::io::Write` 구현 계약을 충족합니다.
        /// - 입력/인자: 없음
        /// - 반환값: `Ok(())`
        /// - 에러: 없음
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// 테스트용 로컬 Axum Gemini 목 서버를 `127.0.0.1:0`에 바인딩해 `(base_url, JoinHandle)`을 반환합니다.
    ///
    /// - 목적: 외부 네트워크 통신 없이 컨트롤러 -> 서비스 -> HTTP 왕복 흐름을 오프라인으로 결정적 검증합니다.
    /// - 입력/인자: `app` - 라우트가 구성된 `axum::Router`
    /// - 반환값: `(http://127.0.0.1:{port}, JoinHandle)`
    /// - 에러: 소켓 바인딩 실패 시 패닉
    async fn spawn_mock_gemini_server(app: Router) -> (String, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("컨트롤러 테스트용 목 서버 바인딩 실패");
        let addr = listener.local_addr().expect("로컬 주소 조회 실패");
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (format!("http://{addr}"), handle)
    }

    /// 인메모리 DB의 `app_settings` 행에 Gemini API 키를 저장합니다.
    ///
    /// - 목적: 정상 호출 경로와 API 키 누락 폴백 경로를 테스트별로 격리 설정합니다.
    /// - 입력/인자: `pool` - 인메모리 DB 풀, `api_key` - 저장할 선택적 API 키
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 설정 조회 또는 갱신 실패 시 패닉
    fn seed_gemini_api_key(pool: &DbPool, api_key: Option<&str>) {
        let mut settings = SettingsRepository::get_settings(pool, "trace-ctrl-seed")
            .expect("기본 설정 조회 실패");
        settings.gemini_api_key = api_key.map(str::to_string);
        SettingsRepository::update_settings(pool, &settings, "trace-ctrl-seed")
            .expect("테스트 API 키 저장 실패");
    }

    /// `handle_generate_search_keywords`의 정상 E2E 응답, 빈 직무명 에러(`PROFILE_FIELD_EMPTY_NAME`), API 키 누락 폴백 및 `trace_id` 로그 전파를 검증합니다.
    ///
    /// - 목적:
    ///   1. Axum `127.0.0.1:0` 목 서버와 인메모리 `DbPool`을 연결해 정상 키워드 배열(`Vec<String>`) 반환 확인
    ///   2. 공백 `profile_name` 입력 시 HTTP 호출 없이 `PROFILE_FIELD_EMPTY_NAME` 반환 및 `trace_id` 보존 확인
    ///   3. API 키 `None` 시 HTTP 호출 없이 3~5개 폴백 키워드 반환 및 `LLM_WARN_API_KEY_MISSING` 로깅 확인
    ///   4. 명시적 `trace_id`와 `None`(UUID 자동 발급) 모두 `profile_controller` 본문/반환/에러 로그에 `-`/`None`/`Empty` 없이 기록됨을 확인
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_handle_generate_search_keywords_e2e_validation_fallback_and_trace_propagation() {
        let _tracing_guard = trace_util::lock_tracing_for_test();
        let buffer = Arc::new(Mutex::new(Vec::new()));
        let writer = TestLogBuffer(Arc::clone(&buffer));

        let subscriber = tracing_subscriber::registry()
            .with(EnvFilter::new("info"))
            .with(trace_util::TraceIdLayer)
            .with(
                tracing_subscriber::fmt::layer()
                    .with_ansi(false)
                    .with_writer(move || writer.clone())
                    .event_format(trace_util::JobPilotLogFormatter),
            );

        let hit_count = Arc::new(AtomicUsize::new(0));

        let (ok_keywords, empty_err, fallback_keywords) =
            tracing::subscriber::with_default(subscriber, || {
                tracing::callsite::rebuild_interest_cache();
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("테스트 Tokio 런타임 생성 실패");

                rt.block_on(async {
                    let app = Router::new()
                        .route(
                            "/v1beta/models/gemini-3.5-flash-lite:generateContent",
                            post(|State(hits): State<Arc<AtomicUsize>>| async move {
                                hits.fetch_add(1, Ordering::SeqCst);
                                (
                                    StatusCode::OK,
                                    Json(json!({
                                        "candidates": [{
                                            "content": {
                                                "parts": [{
                                                    "text": r#"["백엔드 개발자", "Rust", "서버 개발", "Backend"]"#
                                                }]
                                            }
                                        }]
                                    })),
                                )
                            }),
                        )
                        .with_state(Arc::clone(&hit_count));

                    let (base_url, server_handle) = spawn_mock_gemini_server(app).await;
                    let pool = open_in_memory_pool("trace-ctrl-init").expect("인메모리 DB 생성 실패");
                    let llm_service =
                        LlmService::with_base_url(&base_url).expect("LlmService 생성 실패");

                    // 1) API 키가 등록된 정상 E2E 경로 (명시적 trace_id 전달)
                    seed_gemini_api_key(&pool, Some("ctrl-test-gemini-key"));
                    let ok_keywords = handle_generate_search_keywords(
                        &pool,
                        &llm_service,
                        GenerateKeywordsRequest {
                            profile_name: "백엔드 개발자".to_string(),
                            tech_tags: vec!["Rust".to_string(), "Axum".to_string()],
                        },
                        Some("ctrl-trace-e2e-001".to_string()),
                    )
                    .await
                    .expect("정상 키워드 추천 요청은 성공해야 합니다");

                    // 2) 공백 직무명 입력 시 PROFILE_FIELD_EMPTY_NAME 반환 및 HTTP 미호출 검증
                    let empty_err = handle_generate_search_keywords(
                        &pool,
                        &llm_service,
                        GenerateKeywordsRequest {
                            profile_name: "   \t  ".to_string(),
                            tech_tags: vec!["Rust".to_string()],
                        },
                        Some("ctrl-trace-empty-002".to_string()),
                    )
                    .await
                    .expect_err("공백 직무명은 PROFILE_FIELD_EMPTY_NAME 에러를 반환해야 합니다");

                    // 3) API 키 미설정 시 안전 폴백 + trace_id None 자동 UUID 발급 검증
                    seed_gemini_api_key(&pool, None);
                    let fallback_keywords = handle_generate_search_keywords(
                        &pool,
                        &llm_service,
                        GenerateKeywordsRequest {
                            profile_name: "시스템 엔지니어".to_string(),
                            tech_tags: vec!["Rust".to_string(), "Linux".to_string()],
                        },
                        None,
                    )
                    .await
                    .expect("API 키 누락 시 안전 폴백 키워드를 반환해야 합니다");

                    server_handle.abort();
                    (ok_keywords, empty_err, fallback_keywords)
                })
            });

        // 1) 정상 E2E 결과 검증
        assert_eq!(
            ok_keywords,
            vec![
                "백엔드 개발자".to_string(),
                "Rust".to_string(),
                "서버 개발".to_string(),
                "Backend".to_string(),
            ]
        );
        // 정상 호출 1회만 목 서버에 도달해야 합니다(빈 직무명/API 키 누락 경로에서는 0회 추가 호출).
        assert_eq!(hit_count.load(Ordering::SeqCst), 1);

        // 2) 빈 직무명 에러 응답 검증
        assert_eq!(empty_err.code, "PROFILE_FIELD_EMPTY_NAME");
        assert_eq!(empty_err.trace_id, "ctrl-trace-empty-002");

        // 3) API 키 누락 폴백 결과 검증 (3~5개 보장)
        assert_eq!(
            fallback_keywords,
            vec![
                "시스템 엔지니어".to_string(),
                "Rust".to_string(),
                "Linux".to_string(),
            ]
        );

        // 4) tracing 로그 내 trace_id 전파 및 포맷 검증
        let log_output = String::from_utf8(
            buffer
                .lock()
                .expect("테스트 로그 버퍼 잠금 실패")
                .clone(),
        )
        .expect("로그 출력은 UTF-8이어야 합니다");

        let controller_logs: Vec<&str> = log_output
            .lines()
            .filter(|line| line.contains("[job_pilot::controllers::profile_controller]"))
            .collect();
        assert!(
            controller_logs.len() >= 5,
            "컨트롤러 본문 및 ret/err 로그가 최소 5줄 이상 기록되어야 합니다:\n{log_output}"
        );

        let line_regex = regex::Regex::new(
            r"^\[\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}\.\d{3}\] \[(INFO|ERROR|WARN)\] \[job_pilot::controllers::profile_controller\] \[([^\]]+)\] .+$",
        )
        .expect("정규식 컴파일 실패");

        for line in &controller_logs {
            let caps = line_regex
                .captures(line)
                .unwrap_or_else(|| panic!("컨트롤러 로그 라인 형식이 표준과 다릅니다: {line}"));
            let logged_trace_id = caps.get(2).expect("trace_id 그룹").as_str();
            assert_ne!(logged_trace_id, "-", "trace_id가 '-'이면 안 됩니다: {line}");
            assert_ne!(logged_trace_id, "None", "trace_id가 'None'이면 안 됩니다: {line}");
            assert_ne!(logged_trace_id, "Empty", "trace_id가 'Empty'이면 안 됩니다: {line}");
        }

        assert!(
            controller_logs
                .iter()
                .any(|line| line.contains("[ctrl-trace-e2e-001]") && line.contains("return=")),
            "명시적 trace_id가 반환 로그에 포함되어야 합니다:\n{log_output}"
        );
        assert!(
            controller_logs.iter().any(|line| {
                line.contains("[ctrl-trace-empty-002]")
                    && line.contains("PROFILE_FIELD_EMPTY_NAME")
            }),
            "빈 직무명 에러 로그에 ctrl-trace-empty-002 및 PROFILE_FIELD_EMPTY_NAME이 포함되어야 합니다:\n{log_output}"
        );
        assert!(
            log_output.contains("LLM_WARN_API_KEY_MISSING"),
            "API 키 누락 폴백 경고 로그가 기록되어야 합니다:\n{log_output}"
        );
    }
}
