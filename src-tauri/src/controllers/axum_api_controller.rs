//! 데스크톱 앱(Tauri)과 브라우저 유저스크립트(Tampermonkey) 간 로컬 HTTP 통신을 담당하는 Axum API 컨트롤러 모듈.
//!
//! - 목적: `http://127.0.0.1:3000`에서 `GET /api/active-job` 및 `POST /api/applied` 엔드포인트를 제공하고,
//!   CORS 허용(`CorsLayer::permissive()`), 포트 바인딩 실패 격리, `x-trace-id` 추적 및 Tauri 이벤트 방출을 수행합니다.

use std::sync::Arc;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use tower_http::cors::CorsLayer;

use crate::models::{
    ActiveJobSession, ApplyCompletedRequest, ApplyCompletedResponse, JobStatus,
};
use crate::repositories::{DbPool, JobRepository};
use crate::services::SessionService;
use crate::utils::error_util::{self, AppDomain, AppError, AppErrorResponse, UxTag};
use crate::utils::trace_util;

/// 로컬 Axum 세션 서버의 기본 바인딩 주소(`http://localhost:3000`).
pub const AXUM_SERVER_ADDR: &str = "127.0.0.1:3000";

/// 지원 완료 시 프론트엔드로 실시간 상태 변경 이벤트를 방출하기 위한 추상화 트레이트.
///
/// - 목적: 운영 환경에서는 `tauri::AppHandle`로 이벤트를 송출하고, 단위·통합 테스트에서는 스파이 구현체로 대체해 검증할 수 있도록 분리합니다.
pub trait JobEventEmitter: Send + Sync + 'static {
    /// `"job-status-changed"` 이벤트를 `{ "job_id": job_id, "new_status": new_status }` 페이로드로 방출합니다.
    ///
    /// - 목적: SQLite `APPLIED` 반영 직후 React UI에 실시간 공고 상태 갱신 신호를 전달합니다.
    /// - 입력/인자: `job_id` - 갱신된 공고 ID, `new_status` - 변경된 상태 문자열(`"APPLIED"`), `trace_id` - 분산 추적 식별자
    /// - 반환값: 방출 성공 시 `Ok(())`
    /// - 에러: 이벤트 방출 실패 시 원인 문자열 `Err(String)`
    fn emit_job_status_changed(
        &self,
        job_id: i64,
        new_status: &str,
        trace_id: &str,
    ) -> Result<(), String>;
}

impl JobEventEmitter for tauri::AppHandle {
    /// Tauri `AppHandle`을 통해 프론트엔드 웹뷰 전체로 `"job-status-changed"` 이벤트를 방출합니다.
    ///
    /// - 목적: 브라우저에서 입사지원이 완료된 즉시 데스크톱 카드 UI의 상태 배지를 `"APPLIED"`로 동기화합니다.
    /// - 입력/인자: `job_id` - 갱신된 공고 ID, `new_status` - 변경된 상태 문자열, `_trace_id` - 추적 식별자(메서드 계약 유지)
    /// - 반환값: 방출 성공 시 `Ok(())`
    /// - 에러: Tauri 이벤트 직렬화 또는 송출 실패 시 `Err(String)`
    fn emit_job_status_changed(
        &self,
        job_id: i64,
        new_status: &str,
        _trace_id: &str,
    ) -> Result<(), String> {
        use tauri::Emitter;

        self.emit(
            "job-status-changed",
            serde_json::json!({
                "job_id": job_id,
                "new_status": new_status,
            }),
        )
        .map_err(|err| err.to_string())
    }
}

/// Axum HTTP 라우터가 공유하는 백엔드 상태 구조체.
#[derive(Clone)]
pub struct AxumAppState {
    /// SQLite `job_postings` 갱신 및 조회용 스레드 안전 연결 풀.
    pub db_pool: DbPool,
    /// 인메모리 활성 지원 공고 세션 서비스.
    pub session_service: SessionService,
    /// Tauri 프론트엔드 실시간 이벤트 방출기.
    pub event_emitter: Arc<dyn JobEventEmitter>,
}

/// Axum HTTP 요청 헤더에서 `x-trace-id`를 추출·정규화해 현재 `tracing` 스팬에 바인딩합니다.
///
/// - 목적: 브라우저 유저스크립트 또는 HTTP 클라이언트가 전달한 추적 ID를 보존하고, 누락 시 새 UUID v4를 발급해 스팬에 기록합니다.
/// - 입력/인자: `headers` - 수신 HTTP 요청 헤더 맵
/// - 반환값: 정규화 또는 신규 발급된 `trace_id` 문자열
/// - 에러: 없음
fn resolve_and_record_http_trace_id(headers: &HeaderMap) -> String {
    let raw_trace_id = headers
        .get(trace_util::TRACE_ID_HEADER)
        .and_then(|value| value.to_str().ok());
    let resolved_trace_id = trace_util::resolve_trace_id(raw_trace_id);
    tracing::Span::current().record("trace_id", resolved_trace_id.as_str());
    resolved_trace_id
}

/// 리포지토리 계층의 `AppError`를 HTTP 상태 코드 및 `SESSION_ERROR_UPDATE_FAILED` 응답으로 변환합니다.
///
/// - 목적: 대상 공고 미존재(`DB_WARN_NOT_FOUND`)는 HTTP 404로, 기타 DB/연결 오류는 HTTP 500으로 매핑하되 표준 에러 코드 `SESSION_ERROR_UPDATE_FAILED`를 유지합니다.
/// - 입력/인자: `err` - 하위 리포지토리 `AppError`, `trace_id` - 정규화된 분산 추적 식별자
/// - 반환값: `(StatusCode, AppErrorResponse)` 튜플
/// - 에러: 없음
fn map_db_error_to_session_http_error(
    err: AppError,
    trace_id: &str,
) -> (StatusCode, AppErrorResponse) {
    let db_resp = err.to_response();
    let status = if db_resp.code == "DB_WARN_NOT_FOUND" {
        StatusCode::NOT_FOUND
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    };

    let session_resp = AppErrorResponse::new(
        AppDomain::Session,
        UxTag::Error,
        "UPDATE_FAILED",
        format!("지원 완료 상태 DB 반영에 실패했습니다: {}", db_resp.message),
        trace_id,
    );

    tracing::error!(
        trace_id = %trace_id,
        code = %session_resp.code,
        db_code = %db_resp.code,
        "{}",
        session_resp.message
    );

    (status, session_resp)
}

/// 현재 브라우저 지원 세션에 연동된 활성 채용 공고 정보를 반환하는 `GET /api/active-job` 핸들러입니다.
///
/// - 목적: 유저스크립트가 페이지 로드 시 활성 공고 여부 및 자동 선택할 이력서 제목(`target_resume_title`)을 조회할 수 있도록 제공합니다.
/// - 입력/인자: `state` - 공유 `AxumAppState`, `headers` - `x-trace-id` 포함 HTTP 요청 헤더
/// - 반환값: 활성 세션이 있으면 `has_active_job: true` 세션 JSON, 없으면 `has_active_job: false` 및 `null` 필드가 포함된 `Json<ActiveJobSession>`
/// - 에러: 없음 (세션 부재 시에도 `SESSION_WARN_NOT_FOUND` 로깅 후 HTTP 200 빈 세션 반환)
#[tracing::instrument(skip(state, headers), fields(trace_id = tracing::field::Empty), ret)]
pub async fn get_active_job_handler(
    State(state): State<AxumAppState>,
    headers: HeaderMap,
) -> Json<ActiveJobSession> {
    let _resolved_trace_id = resolve_and_record_http_trace_id(&headers);

    let session = state.session_service.get_active_job().await;
    if !session.has_active_job {
        let warn_code = error_util::build_error_code(AppDomain::Session, UxTag::Warn, "NOT_FOUND");
        tracing::info!(code = %warn_code, "현재 활성화된 지원 공고 세션이 없습니다.");
    }

    Json(session)
}

/// 브라우저에서 사용자가 최종 입사지원 제출을 클릭했을 때 호출되는 `POST /api/applied` 핸들러입니다.
///
/// - 목적: SQLite `job_postings`를 `APPLIED` 상태로 갱신하고, Tauri 이벤트(`job-status-changed`)를 방출한 뒤 활성 세션을 초기화합니다.
/// - 입력/인자: `state` - 공유 `AxumAppState`, `headers` - `x-trace-id` 포함 HTTP 요청 헤더, `req` - 지원 완료 공고 식별 페이로드(`ApplyCompletedRequest`)
/// - 반환값: 정상 처리 시 `Ok(Json<ApplyCompletedResponse>)`
/// - 에러: 요청 필드 검증 실패 시 HTTP 400(`SESSION_FIELD_INVALID_REQUEST`), DB 공고 미존재/갱신 실패 시 HTTP 404/500(`SESSION_ERROR_UPDATE_FAILED`)
#[tracing::instrument(skip(state, headers), fields(trace_id = tracing::field::Empty), ret, err(Debug))]
pub async fn post_applied_handler(
    State(state): State<AxumAppState>,
    headers: HeaderMap,
    Json(req): Json<ApplyCompletedRequest>,
) -> Result<Json<ApplyCompletedResponse>, (StatusCode, Json<AppErrorResponse>)> {
    let resolved_trace_id = resolve_and_record_http_trace_id(&headers);

    if req.job_id <= 0 || req.platform.trim().is_empty() || req.external_id.trim().is_empty() {
        let field_resp = AppErrorResponse::new(
            AppDomain::Session,
            UxTag::Field,
            "INVALID_REQUEST",
            "지원 완료 통지 요청에는 유효한 job_id, platform, external_id가 필요합니다.",
            &resolved_trace_id,
        );
        tracing::warn!(code = %field_resp.code, job_id = req.job_id, "{}", field_resp.message);
        return Err((StatusCode::BAD_REQUEST, Json(field_resp)));
    }

    // 현재 인메모리 세션이 없거나 요청 공고 ID와 불일치하더라도 경고만 기록하고 DB 상태 갱신은 정상 진행합니다.
    let active = state.session_service.get_active_job().await;
    if !active.has_active_job || active.job_id != Some(req.job_id) {
        let warn_code = error_util::build_error_code(AppDomain::Session, UxTag::Warn, "NOT_FOUND");
        tracing::warn!(
            code = %warn_code,
            requested_job_id = req.job_id,
            "활성 세션이 없거나 요청 공고 ID와 일치하지 않지만 DB 상태 갱신을 진행합니다."
        );
    }

    let db_pool = state.db_pool.clone();
    let job_id = req.job_id;
    let trace_id_for_db = resolved_trace_id.clone();

    let blocking_result = tokio::task::spawn_blocking(move || {
        let _blocking_span = trace_util::create_request_span(&trace_id_for_db).entered();
        JobRepository::update_job_status(
            &db_pool,
            job_id,
            JobStatus::APPLIED,
            None,
            &trace_id_for_db,
        )
        .map_err(|err| map_db_error_to_session_http_error(err, &trace_id_for_db))?;

        let updated_job =
            JobRepository::get_job_by_id_or_not_found(&db_pool, job_id, &trace_id_for_db)
                .map_err(|err| map_db_error_to_session_http_error(err, &trace_id_for_db))?;

        let applied_at = updated_job
            .applied_at
            .unwrap_or_else(|| chrono::Utc::now().format("%Y-%m-%d %H:%M:%S").to_string());

        Ok::<String, (StatusCode, AppErrorResponse)>(applied_at)
    })
    .await;

    let applied_at = match blocking_result {
        Ok(Ok(ts)) => ts,
        Ok(Err((status, err_resp))) => return Err((status, Json(err_resp))),
        Err(join_err) => {
            let err_resp = AppErrorResponse::new(
                AppDomain::Session,
                UxTag::Error,
                "UPDATE_FAILED",
                format!("지원 완료 상태 DB 반영 작업 실행에 실패했습니다: {join_err}"),
                &resolved_trace_id,
            );
            tracing::error!(code = %err_resp.code, error = %join_err, "{}", err_resp.message);
            return Err((StatusCode::INTERNAL_SERVER_ERROR, Json(err_resp)));
        }
    };

    // DB 상태가 이미 APPLIED로 확정되었으므로 이벤트 방출 실패 시에는 경고만 남기고 HTTP 성공 응답을 유지합니다.
    if let Err(emit_err) =
        state
            .event_emitter
            .emit_job_status_changed(req.job_id, "APPLIED", &resolved_trace_id)
    {
        tracing::warn!(
            job_id = req.job_id,
            error = %emit_err,
            "지원 완료 실시간 이벤트(job-status-changed) 방출에 실패했습니다."
        );
    }

    state.session_service.clear_active_job().await;

    Ok(Json(ApplyCompletedResponse {
        success: true,
        message: "지원 완료 상태가 반영되었습니다.".to_string(),
        applied_at,
    }))
}

/// 브라우저 크로스 도메인 통신을 허용하는 `CorsLayer::permissive()`가 적용된 Axum 라우터를 생성합니다.
///
/// - 목적: `GET /api/active-job`과 `POST /api/applied` 엔드포인트 및 공유 상태를 단일 `axum::Router`로 조립합니다.
/// - 입력/인자: `state` - DB 풀, 세션 서비스, 이벤트 방출기를 포함한 `AxumAppState`
/// - 반환값: CORS 미들웨어가 적용된 `axum::Router`
/// - 에러: 없음
pub fn create_router(state: AxumAppState) -> Router {
    Router::new()
        .route("/api/active-job", get(get_active_job_handler))
        .route("/api/applied", post(post_applied_handler))
        .layer(CorsLayer::permissive())
        .with_state(state)
}

/// 지정된 주소에 로컬 Axum HTTP 서버를 바인딩해 실행합니다.
///
/// - 목적: 포트 충돌 등으로 바인딩 또는 서빙에 실패하더라도 패닉하지 않고 `AXUM_ERROR_BIND`를 반환해 Tauri 데스크톱 앱 전체 크래시를 방지합니다.
/// - 입력/인자: `addr` - 바인딩할 소켓 주소 문자열(예: `"127.0.0.1:3000"`), `state` - 공유 `AxumAppState`
/// - 반환값: 서버 정상 종료 시 `Ok(())`
/// - 에러: 바인딩 또는 서빙 실패 시 `AXUM_ERROR_BIND` 코드의 `AppErrorResponse`
#[tracing::instrument(skip(state), fields(trace_id = tracing::field::Empty), err)]
pub async fn run_axum_server_on_addr(
    addr: &str,
    state: AxumAppState,
) -> Result<(), AppErrorResponse> {
    let trace_id = trace_util::generate_trace_id();
    tracing::Span::current().record("trace_id", trace_id.as_str());

    let listener = tokio::net::TcpListener::bind(addr).await.map_err(|err| {
        let resp = AppErrorResponse::new(
            AppDomain::Axum,
            UxTag::Error,
            "BIND",
            format!("로컬 Axum 서버({addr}) 포트 바인딩에 실패했습니다: {err}"),
            &trace_id,
        );
        tracing::error!(code = %resp.code, error = %err, "{}", resp.message);
        resp
    })?;

    tracing::info!(addr = %addr, "로컬 Axum 세션 서버가 수신 대기를 시작합니다.");
    let router = create_router(state);

    axum::serve(listener, router).await.map_err(|err| {
        let resp = AppErrorResponse::new(
            AppDomain::Axum,
            UxTag::Error,
            "BIND",
            format!("로컬 Axum 서버({addr}) 실행 중 오류가 발생했습니다: {err}"),
            &trace_id,
        );
        tracing::error!(code = %resp.code, error = %err, "{}", resp.message);
        resp
    })?;

    Ok(())
}

/// 기본 주소(`127.0.0.1:3000`)에서 로컬 Axum 세션 서버를 실행합니다.
///
/// - 목적: `main.rs`의 Tauri `setup` 백그라운드 비동기 태스크에서 호출되는 표준 서버 진입점입니다.
/// - 입력/인자: `state` - 공유 `AxumAppState`
/// - 반환값: 서버 정상 종료 시 `Ok(())`
/// - 에러: 바인딩 또는 서빙 실패 시 `AXUM_ERROR_BIND` 코드의 `AppErrorResponse`
pub async fn run_axum_server(state: AxumAppState) -> Result<(), AppErrorResponse> {
    run_axum_server_on_addr(AXUM_SERVER_ADDR, state).await
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use serde_json::{json, Value};
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::EnvFilter;

    use super::*;
    use crate::models::JobPosting;
    use crate::repositories::{lock_conn, open_in_memory_pool};

    /// 통합 테스트에서 방출된 `"job-status-changed"` 이벤트를 기록하는 스파이 구조체.
    #[derive(Debug, Default, Clone)]
    struct RecordingEventEmitter {
        /// `(event_name, payload, trace_id)` 기록 목록.
        events: Arc<Mutex<Vec<(String, Value, String)>>>,
    }

    impl RecordingEventEmitter {
        /// 기록된 이벤트 목록의 복제본을 반환합니다.
        ///
        /// - 목적: 테스트 단언에서 방출 횟수와 페이로드(`job_id`, `new_status`)를 검증합니다.
        /// - 입력/인자: 없음
        /// - 반환값: 기록된 이벤트 튜플 벡터
        /// - 에러: 뮤텍스 잠금 실패 시 패닉
        fn snapshot(&self) -> Vec<(String, Value, String)> {
            self.events
                .lock()
                .expect("이벤트 스파이 잠금 획득 실패")
                .clone()
        }
    }

    impl JobEventEmitter for RecordingEventEmitter {
        /// 방출된 `"job-status-changed"` 이벤트를 메모리 목록에 기록합니다.
        ///
        /// - 목적: Tauri GUI 창 없이도 이벤트 방출 여부와 JSON 페이로드를 결정적으로 검증합니다.
        /// - 입력/인자: `job_id` - 공고 ID, `new_status` - 상태 문자열, `trace_id` - 추적 ID
        /// - 반환값: 항상 `Ok(())`
        /// - 에러: 뮤텍스 잠금 실패 시 패닉
        fn emit_job_status_changed(
            &self,
            job_id: i64,
            new_status: &str,
            trace_id: &str,
        ) -> Result<(), String> {
            self.events
                .lock()
                .expect("이벤트 스파이 잠금 획득 실패")
                .push((
                    "job-status-changed".to_string(),
                    json!({
                        "job_id": job_id,
                        "new_status": new_status,
                    }),
                    trace_id.to_string(),
                ));
            Ok(())
        }
    }

    /// 테스트용 로컬 Axum 서버를 `127.0.0.1:0` 임시 포트에 띄우고 `(base_url, state, emitter, JoinHandle)`을 반환합니다.
    ///
    /// - 목적: 실제 TCP 소켓 기반 HTTP 통신(`reqwest` -> `axum::serve`)을 병렬 포트 충돌 없이 검증합니다.
    /// - 입력/인자: 없음
    /// - 반환값: `(서버 기본 URL, 공유 AxumAppState, 이벤트 스파이, 서버 태스크 핸들)`
    /// - 에러: 인메모리 DB 또는 소켓 바인딩 실패 시 패닉
    async fn spawn_test_axum_server() -> (
        String,
        AxumAppState,
        RecordingEventEmitter,
        tokio::task::JoinHandle<()>,
    ) {
        let db_pool = open_in_memory_pool("axum-test-db-init").expect("인메모리 DB 생성 실패");
        let session_service = SessionService::new();
        let emitter = RecordingEventEmitter::default();

        let state = AxumAppState {
            db_pool,
            session_service,
            event_emitter: Arc::new(emitter.clone()),
        };

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("테스트용 임시 포트 바인딩 실패");
        let addr = listener.local_addr().expect("로컬 바인딩 주소 조회 실패");
        let router = create_router(state.clone());

        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });

        (format!("http://{addr}"), state, emitter, handle)
    }

    /// 프록시를 우회하는 테스트용 `reqwest::Client`를 생성합니다.
    ///
    /// - 목적: 로컬 `127.0.0.1` 요청이 시스템 HTTP 프록시 설정의 영향을 받지 않도록 보장합니다.
    /// - 입력/인자: 없음
    /// - 반환값: `reqwest::Client`
    /// - 에러: 클라이언트 빌드 실패 시 패닉
    fn build_no_proxy_client() -> reqwest::Client {
        reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("테스트용 reqwest 클라이언트 생성 실패")
    }

    /// 인메모리 DB의 `job_postings` 테이블에 테스트용 `NEW` 상태 공고 1건을 삽입하고 `id`를 반환합니다.
    ///
    /// - 목적: `POST /api/applied` 호출 시 `status`와 `applied_at` 컬럼 갱신을 검증할 초기 레코드를 준비합니다.
    /// - 입력/인자: `db_pool` - 공유 SQLite 풀, `platform` - 플랫폼명, `external_id` - 외부 공고 ID
    /// - 반환값: 삽입된 `job_postings.id`
    /// - 에러: Upsert 실패 시 패닉
    fn seed_new_job_posting(db_pool: &DbPool, platform: &str, external_id: &str) -> i64 {
        let job = JobPosting {
            id: None,
            platform: platform.to_string(),
            external_id: external_id.to_string(),
            profile_id: None,
            company_name: "잡파일럿 테스트 기업".to_string(),
            title: "Rust 백엔드 엔지니어".to_string(),
            detail_url: format!("https://www.saramin.co.kr/zf_user/jobs/relay/view?rec_idx={external_id}"),
            deadline: Some("2026-12-31".to_string()),
            applicants_count: 12,
            is_remote: 1,
            location: Some("서울 강남구".to_string()),
            tech_tags: vec!["Rust".to_string(), "Axum".to_string()],
            rrf_score: 0.88,
            match_score: 91,
            status: JobStatus::NEW,
            applied_at: None,
            created_at: None,
            updated_at: None,
        };

        JobRepository::upsert_job_posting(db_pool, &job, "trace-seed-job")
            .expect("테스트용 채용 공고 시드 삽입 실패")
    }

    /// 시나리오 1: Active Job 세션 등록 후 `GET /api/active-job` 호출 시 일치하는 JSON 응답이 반환되는지 검증하고 산출물 1 덤프를 출력합니다.
    ///
    /// - 목적: `has_active_job: true` 상태의 모든 세션 필드가 정확히 직렬화되어 HTTP 200으로 반환됨을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: HTTP 요청 또는 단언 실패 시 패닉
    #[tokio::test]
    async fn test_scenario_1_get_active_job_returns_registered_session() {
        let (base_url, state, _emitter, server_handle) = spawn_test_axum_server().await;
        let client = build_no_proxy_client();

        let expected_session = ActiveJobSession {
            has_active_job: true,
            job_id: Some(77),
            platform: Some("SARAMIN".to_string()),
            external_id: Some("55706180".to_string()),
            company_name: Some("잡파일럿 주식회사".to_string()),
            target_resume_title: Some("백엔드 엔지니어 이력서".to_string()),
            portfolio_url: Some("https://github.com/jobpilot/portfolio".to_string()),
        };
        state.session_service.set_active_job(expected_session.clone()).await;

        let resp = client
            .get(format!("{base_url}/api/active-job"))
            .header(trace_util::TRACE_ID_HEADER, "trace-scenario-1-active")
            .send()
            .await
            .expect("GET /api/active-job 요청 실패");

        assert_eq!(resp.status(), reqwest::StatusCode::OK);
        let body: ActiveJobSession = resp.json().await.expect("ActiveJobSession JSON 파싱 실패");
        assert_eq!(body, expected_session);

        let pretty_json =
            serde_json::to_string_pretty(&body).expect("산출물 1 JSON 직렬화 실패");
        println!("[ARTIFACT_1_ACTIVE_JOB_JSON]\n{pretty_json}");

        server_handle.abort();
    }

    /// 시나리오 2: 활성 세션이 없을 때 `GET /api/active-job`이 `has_active_job: false`와 명시적 `null` 필드를 반환하는지 검증합니다.
    ///
    /// - 목적: 세션 부재 시에도 모든 7개 필드가 누락 없이 JSON `null`로 응답됨을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: HTTP 요청 또는 단언 실패 시 패닉
    #[tokio::test]
    async fn test_scenario_2_get_active_job_returns_empty_session_with_null_fields() {
        let (base_url, _state, _emitter, server_handle) = spawn_test_axum_server().await;
        let client = build_no_proxy_client();

        let resp = client
            .get(format!("{base_url}/api/active-job"))
            .header(trace_util::TRACE_ID_HEADER, "trace-scenario-2-empty")
            .send()
            .await
            .expect("GET /api/active-job 요청 실패");

        assert_eq!(resp.status(), reqwest::StatusCode::OK);
        let raw_json: Value = resp.json().await.expect("응답 JSON Value 파싱 실패");

        assert_eq!(raw_json["has_active_job"], json!(false));
        assert_eq!(raw_json["job_id"], Value::Null);
        assert_eq!(raw_json["platform"], Value::Null);
        assert_eq!(raw_json["external_id"], Value::Null);
        assert_eq!(raw_json["company_name"], Value::Null);
        assert_eq!(raw_json["target_resume_title"], Value::Null);
        assert_eq!(raw_json["portfolio_url"], Value::Null);
        assert_eq!(
            raw_json
                .as_object()
                .expect("JSON 객체여야 합니다")
                .len(),
            7
        );

        server_handle.abort();
    }

    /// 시나리오 3: `POST /api/applied` 호출 시 SQLite `job_postings` 갱신(`APPLIED`), 이벤트 방출, 세션 초기화를 검증하고 산출물 2 덤프를 출력합니다.
    ///
    /// - 목적: 지원 완료 통지가 DB 영속화(`status`, `applied_at`), `job-status-changed` 이벤트 방출, `has_active_job: false` 초기화까지 일관되게 처리됨을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: HTTP 요청, SQL 조회 또는 단언 실패 시 패닉
    #[tokio::test]
    async fn test_scenario_3_post_applied_updates_db_emits_event_and_clears_session() {
        let (base_url, state, emitter, server_handle) = spawn_test_axum_server().await;
        let client = build_no_proxy_client();

        let seeded_job_id = seed_new_job_posting(&state.db_pool, "SARAMIN", "55706180");

        state
            .session_service
            .set_active_job(ActiveJobSession {
                has_active_job: true,
                job_id: Some(seeded_job_id),
                platform: Some("SARAMIN".to_string()),
                external_id: Some("55706180".to_string()),
                company_name: Some("잡파일럿 테스트 기업".to_string()),
                target_resume_title: Some("백엔드 엔지니어 이력서".to_string()),
                portfolio_url: Some("https://github.com/jobpilot".to_string()),
            })
            .await;

        let req_payload = ApplyCompletedRequest {
            job_id: seeded_job_id,
            platform: "SARAMIN".to_string(),
            external_id: "55706180".to_string(),
        };

        let resp = client
            .post(format!("{base_url}/api/applied"))
            .header(trace_util::TRACE_ID_HEADER, "trace-scenario-3-applied")
            .json(&req_payload)
            .send()
            .await
            .expect("POST /api/applied 요청 실패");

        assert_eq!(resp.status(), reqwest::StatusCode::OK);
        let applied_resp: ApplyCompletedResponse =
            resp.json().await.expect("ApplyCompletedResponse 파싱 실패");

        assert!(applied_resp.success);
        assert!(!applied_resp.applied_at.trim().is_empty());

        // SQLite 직접 조회로 status == 'APPLIED' 및 applied_at IS NOT NULL을 검증합니다.
        let (db_status, db_applied_at): (String, Option<String>) = {
            let guard = lock_conn(&state.db_pool, "trace-scenario-3-verify")
                .expect("SQLite 락 획득 실패");
            guard
                .query_row(
                    "SELECT status, applied_at FROM job_postings WHERE id = ?1",
                    rusqlite::params![seeded_job_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .expect("갱신된 job_postings 행 조회 실패")
        };

        assert_eq!(db_status, "APPLIED");
        let persisted_applied_at = db_applied_at
            .clone()
            .expect("applied_at 컬럼이 NULL이면 안 됩니다");
        assert_eq!(applied_resp.applied_at, persisted_applied_at);

        // RecordingEventEmitter가 job-status-changed 이벤트를 정확히 1회 기록했는지 검증합니다.
        let captured_events = emitter.snapshot();
        assert_eq!(captured_events.len(), 1);
        assert_eq!(captured_events[0].0, "job-status-changed");
        assert_eq!(
            captured_events[0].1,
            json!({
                "job_id": seeded_job_id,
                "new_status": "APPLIED",
            })
        );
        assert_eq!(captured_events[0].2, "trace-scenario-3-applied");

        // 후속 GET /api/active-job 조회 시 활성 세션이 초기화되어 있어야 합니다.
        let next_active = client
            .get(format!("{base_url}/api/active-job"))
            .send()
            .await
            .expect("후속 GET /api/active-job 요청 실패")
            .json::<ActiveJobSession>()
            .await
            .expect("후속 ActiveJobSession 파싱 실패");
        assert!(!next_active.has_active_job);
        assert_eq!(next_active, ActiveJobSession::empty());

        let pretty_resp =
            serde_json::to_string_pretty(&applied_resp).expect("산출물 2 JSON 직렬화 실패");
        println!(
            "[ARTIFACT_2_APPLIED_AND_DB]\n{pretty_resp}\nSQLite job_postings(id={seeded_job_id}) => status='{db_status}', applied_at='{persisted_applied_at}'"
        );

        server_handle.abort();
    }

    /// 시나리오 4: 브라우저 Origin의 Preflight `OPTIONS /api/applied` 요청에 `Access-Control-Allow-Origin: *`가 응답되는지 검증합니다.
    ///
    /// - 목적: `CorsLayer::permissive()`가 사람인 등 외부 브라우저 출처의 CORS Preflight를 정상 허용함을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: HTTP 요청 또는 헤더 단언 실패 시 패닉
    #[tokio::test]
    async fn test_scenario_4_cors_preflight_returns_allow_origin_wildcard() {
        let (base_url, _state, _emitter, server_handle) = spawn_test_axum_server().await;
        let client = build_no_proxy_client();

        let resp = client
            .request(reqwest::Method::OPTIONS, format!("{base_url}/api/applied"))
            .header("Origin", "https://www.saramin.co.kr")
            .header("Access-Control-Request-Method", "POST")
            .header("Access-Control-Request-Headers", "content-type,x-trace-id")
            .send()
            .await
            .expect("OPTIONS /api/applied Preflight 요청 실패");

        assert_eq!(resp.status(), reqwest::StatusCode::OK);
        let allow_origin = resp
            .headers()
            .get("access-control-allow-origin")
            .and_then(|v| v.to_str().ok());
        assert_eq!(allow_origin, Some("*"));

        server_handle.abort();
    }

    /// 시나리오 5-A/B: 포트 충돌 격리(`AXUM_ERROR_BIND`), 미존재 공고 404(`SESSION_ERROR_UPDATE_FAILED`), 잘못된 요청 400을 검증합니다.
    ///
    /// - 목적: 이미 점유된 주소 바인딩 시 패닉 없이 `AXUM_ERROR_BIND`를 반환하고, 존재하지 않는 `job_id` 통지 시 404와 함께 이벤트가 방출되지 않음을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 소켓, HTTP 요청 또는 단언 실패 시 패닉
    #[tokio::test]
    async fn test_scenario_5_bind_conflict_isolation_and_error_paths() {
        // 1) 포트 충돌 시 패닉 없이 AXUM_ERROR_BIND 반환 검증
        let occupied_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("점유용 임시 소켓 바인딩 실패");
        let occupied_addr = occupied_listener
            .local_addr()
            .expect("점유 소켓 주소 조회 실패");

        let bind_test_state = AxumAppState {
            db_pool: open_in_memory_pool("trace-bind-test").expect("인메모리 DB 생성 실패"),
            session_service: SessionService::new(),
            event_emitter: Arc::new(RecordingEventEmitter::default()),
        };

        let bind_err = run_axum_server_on_addr(&occupied_addr.to_string(), bind_test_state)
            .await
            .expect_err("점유된 포트 바인딩은 AXUM_ERROR_BIND 에러를 반환해야 합니다");
        assert_eq!(bind_err.code, "AXUM_ERROR_BIND");
        drop(occupied_listener);

        // 2) 존재하지 않는 DB job_id에 대한 POST /api/applied 시 404 + SESSION_ERROR_UPDATE_FAILED + 이벤트 미방출 검증
        let (base_url, _state, emitter, server_handle) = spawn_test_axum_server().await;
        let client = build_no_proxy_client();

        let missing_resp = client
            .post(format!("{base_url}/api/applied"))
            .header(trace_util::TRACE_ID_HEADER, "trace-missing-job-404")
            .json(&ApplyCompletedRequest {
                job_id: 999_999,
                platform: "JOBKOREA".to_string(),
                external_id: "48901234".to_string(),
            })
            .send()
            .await
            .expect("미존재 공고 POST /api/applied 요청 실패");

        assert_eq!(missing_resp.status(), reqwest::StatusCode::NOT_FOUND);
        let err_body: AppErrorResponse = missing_resp
            .json()
            .await
            .expect("404 AppErrorResponse JSON 파싱 실패");
        assert_eq!(err_body.code, "SESSION_ERROR_UPDATE_FAILED");
        assert_eq!(err_body.trace_id, "trace-missing-job-404");
        assert!(
            emitter.snapshot().is_empty(),
            "DB 갱신 실패 시 이벤트가 방출되면 안 됩니다"
        );

        // 3) 잘못된 요청 페이로드(job_id <= 0) 시 400 + SESSION_FIELD_INVALID_REQUEST 검증
        let invalid_resp = client
            .post(format!("{base_url}/api/applied"))
            .header(trace_util::TRACE_ID_HEADER, "trace-invalid-req-400")
            .json(&ApplyCompletedRequest {
                job_id: 0,
                platform: " ".to_string(),
                external_id: "".to_string(),
            })
            .send()
            .await
            .expect("잘못된 요청 POST /api/applied 전송 실패");

        assert_eq!(invalid_resp.status(), reqwest::StatusCode::BAD_REQUEST);
        let invalid_body: AppErrorResponse = invalid_resp
            .json()
            .await
            .expect("400 AppErrorResponse JSON 파싱 실패");
        assert_eq!(invalid_body.code, "SESSION_FIELD_INVALID_REQUEST");
        assert_eq!(invalid_body.trace_id, "trace-invalid-req-400");

        server_handle.abort();
    }

    /// 테스트 실행 중 `axum_api_controller` 핸들러의 `tracing` 로그 출력을 메모리 버퍼에 캡처하는 공유 라이터.
    #[derive(Clone)]
    struct TestLogBuffer(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for TestLogBuffer {
        /// 바이트 슬라이스를 공유 로그 버퍼에 추가합니다.
        ///
        /// - 목적: `axum_api_controller` 핸들러의 본문·`ret`·`err` 로그에 `x-trace-id`가 바인딩되었는지 검증합니다.
        /// - 입력/인자: `buf` - 기록할 UTF-8 바이트 슬라이스
        /// - 반환값: 기록된 바이트 수
        /// - 에러: 뮤텍스 잠금 실패 시 패닉
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .expect("테스트 로그 버퍼 잠금 실패")
                .extend_from_slice(buf);
            Ok(buf.len())
        }

        /// 출력 버퍼 플러시를 수행합니다.
        ///
        /// - 목적: `std::io::Write` 트레이트 계약을 충족합니다.
        /// - 입력/인자: 없음
        /// - 반환값: `Ok(())`
        /// - 에러: 없음
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// 시나리오 5-C: `axum_api_controller` 핸들러의 `#[tracing::instrument]` 스팬에 `x-trace-id`가 누락 없이 기록되는지 검증합니다.
    ///
    /// - 목적: `GET /api/active-job`과 `POST /api/applied`의 본문 로그 및 `ret`/`err` 자동 로그 모두에서 `[-]`, `[None]`, `[Empty]` 대신 실제 `trace_id`가 출력됨을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 로그 형식 불일치 또는 `trace_id` 누락 시 패닉
    #[test]
    fn test_scenario_5_axum_handlers_propagate_x_trace_id_to_tracing_logs() {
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

        tracing::subscriber::with_default(subscriber, || {
            tracing::callsite::rebuild_interest_cache();
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("테스트 Tokio 런타임 생성 실패");

            rt.block_on(async {
                let (base_url, state, _emitter, server_handle) = spawn_test_axum_server().await;
                let seeded_job_id = seed_new_job_posting(&state.db_pool, "INCRUIT", "90112233");
                let client = build_no_proxy_client();

                // 1) GET /api/active-job with x-trace-id
                let get_resp = client
                    .get(format!("{base_url}/api/active-job"))
                    .header(trace_util::TRACE_ID_HEADER, "axum-trace-get-101")
                    .send()
                    .await
                    .expect("GET /api/active-job 요청 실패");
                assert_eq!(get_resp.status(), reqwest::StatusCode::OK);

                // 2) POST /api/applied with x-trace-id
                let post_resp = client
                    .post(format!("{base_url}/api/applied"))
                    .header(trace_util::TRACE_ID_HEADER, "axum-trace-post-202")
                    .json(&ApplyCompletedRequest {
                        job_id: seeded_job_id,
                        platform: "INCRUIT".to_string(),
                        external_id: "90112233".to_string(),
                    })
                    .send()
                    .await
                    .expect("POST /api/applied 요청 실패");
                assert_eq!(post_resp.status(), reqwest::StatusCode::OK);

                // 3) POST /api/applied 404 error path (spawn_blocking 내부 로그까지 trace_id 전파 확인)
                let err_resp = client
                    .post(format!("{base_url}/api/applied"))
                    .header(trace_util::TRACE_ID_HEADER, "axum-trace-err-303")
                    .json(&ApplyCompletedRequest {
                        job_id: 888_888,
                        platform: "INCRUIT".to_string(),
                        external_id: "00000000".to_string(),
                    })
                    .send()
                    .await
                    .expect("미존재 공고 POST /api/applied 요청 실패");
                assert_eq!(err_resp.status(), reqwest::StatusCode::NOT_FOUND);

                server_handle.abort();
            });
        });

        let log_output = String::from_utf8(
            buffer
                .lock()
                .expect("테스트 로그 버퍼 잠금 실패")
                .clone(),
        )
        .expect("로그 출력은 유효한 UTF-8이어야 합니다");

        let handler_logs: Vec<&str> = log_output
            .lines()
            .filter(|line| line.contains("[job_pilot::controllers::axum_api_controller]"))
            .collect();

        assert!(
            handler_logs.len() >= 4,
            "Axum 핸들러 본문 및 ret 로그가 최소 4줄 이상 출력되어야 합니다:\n{log_output}"
        );

        let line_regex = regex::Regex::new(
            r"^\[\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}\.\d{3}\] \[(INFO|WARN|ERROR)\] \[job_pilot::controllers::axum_api_controller\] \[([^\]]+)\] .+$",
        )
        .expect("로그 라인 정규식 컴파일 실패");

        for line in &handler_logs {
            let caps = line_regex
                .captures(line)
                .unwrap_or_else(|| panic!("Axum 핸들러 로그 형식이 표준과 다릅니다: {line}"));
            let logged_trace_id = caps.get(2).expect("trace_id 캡처 그룹").as_str();
            assert_ne!(logged_trace_id, "-", "trace_id가 '-'이면 안 됩니다: {line}");
            assert_ne!(
                logged_trace_id, "None",
                "trace_id가 'None'이면 안 됩니다: {line}"
            );
            assert_ne!(
                logged_trace_id, "Empty",
                "trace_id가 'Empty'이면 안 됩니다: {line}"
            );
        }

        assert!(
            handler_logs
                .iter()
                .any(|line| line.contains("[axum-trace-get-101]") && line.contains("SESSION_WARN_NOT_FOUND")),
            "GET 핸들러 로그에 axum-trace-get-101 및 SESSION_WARN_NOT_FOUND가 포함되어야 합니다:\n{log_output}"
        );
        assert!(
            handler_logs
                .iter()
                .any(|line| line.contains("[axum-trace-post-202]") && line.contains("return=")),
            "POST 핸들러 반환 로그에 axum-trace-post-202가 포함되어야 합니다:\n{log_output}"
        );
        assert!(
            handler_logs.iter().any(|line| {
                line.contains("[axum-trace-err-303]")
                    && line.contains("SESSION_ERROR_UPDATE_FAILED")
            }),
            "POST 404 에러 로그에 axum-trace-err-303 및 SESSION_ERROR_UPDATE_FAILED가 포함되어야 합니다:\n{log_output}"
        );
    }
}
