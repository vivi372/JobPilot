//! 채용 플랫폼 웹 페이지 수집 및 HTML 파싱을 담당하는 크롤러 계층 모듈.

use std::time::Duration;

use reqwest::{RequestBuilder, StatusCode};
use tokio::sync::{Semaphore, SemaphorePermit};
use tokio::task::JoinError;

use crate::utils::error_util::{AppDomain, AppError, AppErrorResponse, UxTag};
use crate::utils::trace_util;

/// 3사 실측 목록 HTML 덤프 기반 스파이크 파서 및 검증 모듈.
pub mod spike_parser;

/// 3사 실측 상세 HTML 덤프 기반 스파이크 파서 및 검증 모듈.
pub mod spike_detail_parser;

/// 사람인 채용 목록 및 `view-detail` 2차 폴백 상세 수집 크롤러 모듈.
pub mod saramin_crawler;

/// 잡코리아 AJAX POST 목록 및 상세 페이지 수집 크롤러 모듈.
pub mod jobkorea_crawler;

/// 인크루트 EUC-KR 기반 목록 및 상세 페이지 수집 크롤러 모듈.
pub mod incruit_crawler;

/// 3사 병렬 목록 수집 및 상세 페이지 Lazy 수집을 조율하는 오케스트레이터 모듈.
pub mod crawl_manager;

/// 통합 경력 조건(`CareerFilter`)을 사람인·잡코리아 검색 파라미터로 변환하는 순수 매퍼 모듈.
pub mod career_mapper;

#[allow(unused_imports)] // Task 05(서비스 파이프라인) 및 통합 테스트에서 사용 예정
pub use crawl_manager::CrawlManager;
#[allow(unused_imports)] // Task 05(랭킹 모델·필터/랭킹 서비스) 및 통합 테스트에서 사용 예정
pub use spike_parser::RawJobItem;

/// 크롤러 3사 및 병렬 오케스트레이터의 대상 엔드포인트·동시성·타임아웃 설정 구조체.
#[derive(Debug, Clone)]
#[allow(dead_code)] // Task 04 Milestone 2B(CrawlManager) 및 Task 05+에서 사용 예정
pub struct CrawlConfig {
    /// 사람인 기본 호스트 URL (기본값: `"https://www.saramin.co.kr"`).
    pub saramin_base_url: String,
    /// 잡코리아 기본 호스트 URL (기본값: `"https://www.jobkorea.co.kr"`).
    pub jobkorea_base_url: String,
    /// 인크루트 검색 기본 호스트 URL (기본값: `"https://search.incruit.com"`).
    pub incruit_search_base_url: String,
    /// 인크루트 상세 공고 기본 호스트 URL (기본값: `"https://job.incruit.com"`).
    pub incruit_job_base_url: String,
    /// 세마포어로 제한할 최대 동시 HTTP 요청 수 (기본값: `6`, 허용 범위: `5..=8`).
    pub max_concurrent_requests: usize,
    /// 개별 HTTP 요청 타임아웃 기간 (기본값: `15초`).
    pub request_timeout: Duration,
}

impl Default for CrawlConfig {
    /// 운영 환경 기본 엔드포인트, 동시성(`6`), 요청 타임아웃(`15초`)으로 `CrawlConfig`를 초기화합니다.
    ///
    /// - 목적: 별도 설정 없이 즉시 운영 크롤링 파이프라인을 구성할 수 있는 안전한 기본값을 제공합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 기본값이 채워진 `CrawlConfig` 인스턴스
    /// - 에러: 없음
    fn default() -> Self {
        Self {
            saramin_base_url: "https://www.saramin.co.kr".to_string(),
            jobkorea_base_url: "https://www.jobkorea.co.kr".to_string(),
            incruit_search_base_url: "https://search.incruit.com".to_string(),
            incruit_job_base_url: "https://job.incruit.com".to_string(),
            max_concurrent_requests: 6,
            request_timeout: Duration::from_secs(15),
        }
    }
}

#[allow(dead_code)] // Task 04 Milestone 2B(CrawlManager) 및 Task 05+에서 사용 예정
impl CrawlConfig {
    /// 설정된 동시 요청 수(`max_concurrent_requests`)를 아키텍처 허용 범위(`5..=8`)로 보정해 반환합니다.
    ///
    /// - 목적: 세마포어 동시성 불변식(`Semaphore(5..=8)`)을 항상 보장하여 과도한 차단이나 직렬화 저하를 방지합니다.
    /// - 입력/인자: `&self` - `CrawlConfig` 참조
    /// - 반환값: `5` 이상 `8` 이하로 클램프된 동시 요청 상한값(`usize`)
    /// - 에러: 없음
    pub fn clamped_concurrency(&self) -> usize {
        self.max_concurrent_requests.clamp(5, 8)
    }
}

/// 크롤링 세마포어 퍼밋을 비동기로 획득하며 세마포어 종료 시 패닉 없이 `AppError::Internal`을 반환합니다.
///
/// - 목적: `.unwrap()` 없이 동시 HTTP 요청 슬롯을 안전하게 확보합니다.
/// - 입력/인자: `semaphore` - 동시 요청 제어용 `tokio::sync::Semaphore` 참조, `trace_id` - 정규화된 분산 추적 식별자
/// - 반환값: 획득한 `SemaphorePermit<'_>`
/// - 에러: 세마포어가 닫힌 경우 `AppError::Internal`(`SYSTEM_FATAL_SEMAPHORE_CLOSED`) 반환
#[allow(clippy::result_large_err)]
pub(crate) async fn acquire_crawl_permit<'a>(
    semaphore: &'a Semaphore,
    trace_id: &str,
) -> Result<SemaphorePermit<'a>, AppError> {
    semaphore.acquire().await.map_err(|err| {
        AppError::internal(
            "SEMAPHORE_CLOSED",
            format!("크롤링 세마포어 획득에 실패했습니다: {err}"),
            trace_id,
        )
    })
}

/// `reqwest::Error`를 크롤링 도메인 표준 에러(`CRAWL_WARN_TIMEOUT` 또는 `CRAWL_ERROR_NETWORK`)로 매핑합니다.
///
/// - 목적: 요청 전송(`.send()`)과 본문 수신(`.text()`/`.bytes()`) 양쪽에서 발생한 네트워크·타임아웃 오류를 일관되게 분류합니다.
/// - 입력/인자: `err` - 발생한 `reqwest::Error` 참조, `platform_label` - 플랫폼 한글명, `trace_id` - 정규화된 추적 ID
/// - 반환값: 타임아웃이면 `CRAWL_WARN_TIMEOUT`, 그 외 연결/전송/수신 오류면 `CRAWL_ERROR_NETWORK`
/// - 에러: 없음
pub(crate) fn map_reqwest_error(
    err: &reqwest::Error,
    platform_label: &str,
    trace_id: &str,
) -> AppError {
    if err.is_timeout() {
        AppError::Structured(AppErrorResponse::new(
            AppDomain::Crawl,
            UxTag::Warn,
            "TIMEOUT",
            format!("{platform_label} 요청 응답 시간이 초과되었습니다: {err}"),
            trace_id,
        ))
    } else {
        AppError::Structured(AppErrorResponse::new(
            AppDomain::Crawl,
            UxTag::Error,
            "NETWORK",
            format!("{platform_label} 네트워크 요청 처리 중 오류가 발생했습니다: {err}"),
            trace_id,
        ))
    }
}

/// HTTP 응답 상태 코드를 검사하여 429 스로틀링 및 비정상 상태(4xx/5xx)를 표준 에러로 변환합니다.
///
/// - 목적: `429 Too Many Requests`는 경고(`CRAWL_WARN_THROTTLED`), 그 외 비성공 상태 코드는 네트워크 오류(`CRAWL_ERROR_NETWORK`)로 규격화합니다.
/// - 입력/인자: `status` - HTTP 응답 `StatusCode`, `platform_label` - 플랫폼 한글명, `trace_id` - 정규화된 추적 ID
/// - 반환값: 성공 상태(`2xx`)이면 `Ok(())`
/// - 에러: `429` 시 `CRAWL_WARN_THROTTLED`, 기타 비성공 상태 시 `CRAWL_ERROR_NETWORK`
#[allow(clippy::result_large_err)]
pub(crate) fn check_response_status(
    status: StatusCode,
    platform_label: &str,
    trace_id: &str,
) -> Result<(), AppError> {
    if status == StatusCode::TOO_MANY_REQUESTS {
        return Err(AppError::Structured(AppErrorResponse::new(
            AppDomain::Crawl,
            UxTag::Warn,
            "THROTTLED",
            format!("{platform_label} 요청 빈도 제한(HTTP 429)이 감지되었습니다."),
            trace_id,
        )));
    }

    if !status.is_success() {
        return Err(AppError::Structured(AppErrorResponse::new(
            AppDomain::Crawl,
            UxTag::Error,
            "NETWORK",
            format!(
                "{platform_label} 서버가 비정상 HTTP 상태 코드를 반환했습니다(HTTP {}).",
                status.as_u16()
            ),
            trace_id,
        )));
    }

    Ok(())
}

/// 세마포어 제어 하에 HTTP 요청을 실행하고 UTF-8 텍스트 본문을 읽은 뒤 즉시 퍼밋을 해제합니다.
///
/// - 목적: 모든 HTTP 요청에 `x-trace-id` 헤더 전파, 타임아웃/네트워크/상태코드 매핑, `spawn_blocking` 진입 전 퍼밋 해제를 강제합니다.
/// - 입력/인자: `request` - 전송할 `reqwest::RequestBuilder`, `semaphore` - 동시성 제어 세마포어, `platform_label` - 플랫폼 한글명, `trace_id` - 정규화된 추적 ID
/// - 반환값: 수신된 응답 본문 `String`
/// - 에러: 세마포어 닫힘, 타임아웃(`CRAWL_WARN_TIMEOUT`), 스로틀링(`CRAWL_WARN_THROTTLED`), 네트워크/HTTP 오류(`CRAWL_ERROR_NETWORK`)
#[allow(clippy::result_large_err)]
pub(crate) async fn execute_text_request(
    request: RequestBuilder,
    semaphore: &Semaphore,
    platform_label: &str,
    trace_id: &str,
) -> Result<String, AppError> {
    let permit = acquire_crawl_permit(semaphore, trace_id).await?;
    let response = request
        .header(trace_util::TRACE_ID_HEADER, trace_id)
        .send()
        .await
        .map_err(|err| map_reqwest_error(&err, platform_label, trace_id))?;

    check_response_status(response.status(), platform_label, trace_id)?;

    let body = response
        .text()
        .await
        .map_err(|err| map_reqwest_error(&err, platform_label, trace_id))?;
    drop(permit);

    Ok(body)
}

/// 세마포어 제어 하에 HTTP 요청을 실행하고 원시 바이트 본문을 읽은 뒤 즉시 퍼밋을 해제합니다.
///
/// - 목적: `EUC-KR` 등 비UTF-8 응답(인크루트)을 손상 없이 바이트 그대로 수신하고, 디코딩/파싱(`spawn_blocking`) 전에 세마포어 퍼밋을 해제합니다.
/// - 입력/인자: `request` - 전송할 `reqwest::RequestBuilder`, `semaphore` - 동시성 제어 세마포어, `platform_label` - 플랫폼 한글명, `trace_id` - 정규화된 추적 ID
/// - 반환값: 수신된 원시 응답 바이트 벡터 `Vec<u8>`
/// - 에러: 세마포어 닫힘, 타임아웃(`CRAWL_WARN_TIMEOUT`), 스로틀링(`CRAWL_WARN_THROTTLED`), 네트워크/HTTP 오류(`CRAWL_ERROR_NETWORK`)
#[allow(clippy::result_large_err)]
pub(crate) async fn execute_bytes_request(
    request: RequestBuilder,
    semaphore: &Semaphore,
    platform_label: &str,
    trace_id: &str,
) -> Result<Vec<u8>, AppError> {
    let permit = acquire_crawl_permit(semaphore, trace_id).await?;
    let response = request
        .header(trace_util::TRACE_ID_HEADER, trace_id)
        .send()
        .await
        .map_err(|err| map_reqwest_error(&err, platform_label, trace_id))?;

    check_response_status(response.status(), platform_label, trace_id)?;

    let bytes = response
        .bytes()
        .await
        .map_err(|err| map_reqwest_error(&err, platform_label, trace_id))?
        .to_vec();
    drop(permit);

    Ok(bytes)
}

/// `tokio::task::spawn_blocking` 작업의 `JoinError`를 `CRAWL_WARN_PARSE_FAILED` 에러로 변환합니다.
///
/// - 목적: CPU 바운드 HTML 파싱 태스크가 패닉 또는 취소로 종료되었을 때 호출 체인이 패닉 없이 구조화된 에러를 받도록 합니다.
/// - 입력/인자: `err` - 발생한 `tokio::task::JoinError`, `platform_label` - 플랫폼 한글명, `trace_id` - 정규화된 추적 ID
/// - 반환값: `CRAWL_WARN_PARSE_FAILED` 규격의 `AppError`
/// - 에러: 없음
pub(crate) fn map_join_error(err: JoinError, platform_label: &str, trace_id: &str) -> AppError {
    AppError::Structured(AppErrorResponse::new(
        AppDomain::Crawl,
        UxTag::Warn,
        "PARSE_FAILED",
        format!("{platform_label} HTML 파싱 태스크 실행 중 오류가 발생했습니다: {err}"),
        trace_id,
    ))
}

/// 상세 크롤링 대상 공고의 `external_id`가 비어 있지 않은지 검증하고 앞뒤 공백을 제거합니다.
///
/// - 목적: 빈 `external_id`로 잘못된 상세 페이지 URL을 호출하는 것을 사전에 차단합니다.
/// - 입력/인자: `external_id` - 공고 고유 식별자 문자열 슬라이스, `platform_label` - 플랫폼 한글명, `trace_id` - 정규화된 추적 ID
/// - 반환값: 앞뒤 공백이 제거된 유효 `external_id` 슬라이스(`&str`)
/// - 에러: 빈 문자열이거나 공백만 있는 경우 `CRAWL_WARN_PARSE_FAILED` 반환
#[allow(clippy::result_large_err)]
pub(crate) fn validate_non_empty_external_id<'a>(
    external_id: &'a str,
    platform_label: &str,
    trace_id: &str,
) -> Result<&'a str, AppError> {
    let trimmed = external_id.trim();
    if trimmed.is_empty() {
        return Err(AppError::Structured(AppErrorResponse::new(
            AppDomain::Crawl,
            UxTag::Warn,
            "PARSE_FAILED",
            format!("{platform_label} 상세 조회에 필요한 external_id가 비어 있습니다."),
            trace_id,
        )));
    }
    Ok(trimmed)
}
