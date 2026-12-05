//! 3대 채용 플랫폼 병렬 크롤링 및 상세 페이지 Lazy 수집을 조율하는 오케스트레이터 모듈.

use std::collections::HashSet;
use std::sync::Arc;

use tokio::sync::Semaphore;

use crate::crawlers::incruit_crawler::IncruitCrawler;
use crate::crawlers::jobkorea_crawler::JobKoreaCrawler;
use crate::crawlers::saramin_crawler::SaraminCrawler;
use crate::crawlers::spike_parser::RawJobItem;
use crate::crawlers::CrawlConfig;
use crate::helpers::location_helper::PlatformLocationCodes;
use crate::models::job::JobPosting;
use crate::utils::error_util::{AppDomain, AppError, AppErrorResponse, UxTag};
use crate::utils::trace_util;

/// 크롤러 HTTP 클라이언트에 설정하는 기본 데스크톱 브라우저 User-Agent 문자열.
const DEFAULT_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// 병렬 목록 수집 태스크에서 대상 플랫폼 크롤러를 동종 퓨처로 분기하기 위한 내부 열거형.
///
/// - 목적: `futures_util::future::join_all`에 서로 다른 플랫폼 크롤러 호출을 박싱 없이 단일 퓨처 타입으로 전달합니다.
/// - 입력/인자: 각 변형은 해당 플랫폼 크롤러 참조를 보관합니다.
/// - 반환값: 해당 없음(내부 디스패치 열거형)
/// - 에러: 해당 없음
#[allow(dead_code)]
enum PlatformTarget<'a> {
    /// 사람인 크롤러 참조.
    Saramin(&'a SaraminCrawler),
    /// 잡코리아 크롤러 참조.
    JobKorea(&'a JobKoreaCrawler),
    /// 인크루트 크롤러 참조 (비활성화).
    Incruit(&'a IncruitCrawler),
}

/// 3사(사람인·잡코리아·인크루트) 크롤링의 비동기 병렬 실행, 세마포어 동시성 제어 및 결함 격리를 조율하는 매니저.
#[derive(Debug, Clone)]
#[allow(dead_code)] // Task 05(검색·수집 서비스 파이프라인) 및 컨트롤러 계층에서 사용 예정
pub struct CrawlManager {
    /// 모든 플랫폼 크롤러가 공유하는 비동기 HTTP 클라이언트.
    client: reqwest::Client,
    /// 전체 아웃바운드 HTTP 요청 동시성을 `5..=8` 범위로 제한하는 공유 세마포어.
    semaphore: Arc<Semaphore>,
    /// 플랫폼 기준 URL·동시성 상한·요청 타임아웃 설정.
    config: CrawlConfig,
}

#[allow(dead_code)] // Task 05(검색·수집 서비스 파이프라인) 및 컨트롤러 계층에서 사용 예정
impl CrawlManager {
    /// 기본 운영 설정(`CrawlConfig::default()`)으로 `CrawlManager`를 생성합니다.
    ///
    /// - 목적: 운영 URL, 동시성 6, 요청 타임아웃 15초가 적용된 기본 병렬 크롤링 오케스트레이터를 초기화합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 초기화된 `CrawlManager` 인스턴스
    /// - 에러: HTTP 클라이언트 생성 실패 시 `CRAWL_ERROR_NETWORK` 반환
    #[allow(clippy::result_large_err)]
    pub fn new() -> Result<Self, AppError> {
        Self::with_config(CrawlConfig::default())
    }

    /// 사용자 지정 `CrawlConfig`를 적용해 `CrawlManager`를 생성합니다.
    ///
    /// - 목적: 설정된 타임아웃과 브라우저 `User-Agent`로 공유 `reqwest::Client`를 생성하고, `clamped_concurrency()`(`5..=8`) 크기의 세마포어를 구성합니다.
    /// - 입력/인자: `config` - 플랫폼 엔드포인트·동시성·타임아웃을 담은 `CrawlConfig`
    /// - 반환값: 지정된 설정이 반영된 `CrawlManager` 인스턴스
    /// - 에러: `reqwest::Client` 빌드 실패 시 `CRAWL_ERROR_NETWORK` 반환
    #[allow(clippy::result_large_err)]
    pub fn with_config(config: CrawlConfig) -> Result<Self, AppError> {
        let mut client_builder = reqwest::Client::builder()
            .timeout(config.request_timeout)
            .user_agent(DEFAULT_USER_AGENT);
        if has_loopback_base_url(&config) {
            client_builder = client_builder.no_proxy();
        }

        let client = client_builder
            .build()
            .map_err(|err| {
                AppError::Structured(AppErrorResponse::new(
                    AppDomain::Crawl,
                    UxTag::Error,
                    "NETWORK",
                    format!("크롤링 HTTP 클라이언트 초기화에 실패했습니다: {err}"),
                    trace_util::generate_trace_id(),
                ))
            })?;

        let semaphore = Arc::new(Semaphore::new(config.clamped_concurrency()));

        Ok(Self {
            client,
            semaphore,
            config,
        })
    }

    /// 키워드 목록에 대해 사람인·잡코리아·인크루트 3사 목록 크롤링을 병렬 실행하고 결함을 격리합니다.
    ///
    /// - 목적: 유효 키워드를 정제·중복 제거한 뒤 `(플랫폼 × 키워드)` 모든 조합을 `join_all`로 동시 실행하며,
    ///   일부 플랫폼/키워드가 실패해도 `tracing::error!` 로깅 후 나머지 정상 플랫폼의 수집 결과를 반환합니다.
    /// - 입력/인자: `keywords` - 검색 키워드 문자열 슬라이스, `trace_id` - 분산 추적 식별자(공백 시 UUID 자동 발급)
    /// - 반환값: 정상 응답한 플랫폼들에서 병합된 `Vec<RawJobItem>` (유효 키워드가 없으면 빈 벡터)
    /// - 에러: 모든 `(플랫폼, 키워드)` 작업이 전부 실패한 경우 마지막 `AppError`(예: `CRAWL_ERROR_NETWORK`, `CRAWL_WARN_TIMEOUT`) 전파
    #[tracing::instrument(skip(self), ret, err)]
    #[allow(clippy::result_large_err)]
    pub async fn crawl_all_platforms(
        &self,
        keywords: &[String],
        trace_id: &str,
    ) -> Result<Vec<RawJobItem>, AppError> {
        self.crawl_all_platforms_with_locations(
            keywords,
            &PlatformLocationCodes::default_seoul_gyeonggi(),
            trace_id,
        )
        .await
    }

    /// 키워드 목록과 동적 지역 코드(`PlatformLocationCodes`)에 대해 3사 목록 크롤링을 병렬 실행합니다.
    #[tracing::instrument(skip(self), ret, err)]
    #[allow(clippy::result_large_err)]
    pub async fn crawl_all_platforms_with_locations(
        &self,
        keywords: &[String],
        locations: &PlatformLocationCodes,
        trace_id: &str,
    ) -> Result<Vec<RawJobItem>, AppError> {
        self.crawl_all_platforms_with_filters_impl(keywords, locations, None, trace_id)
            .await
    }

    /// 키워드 목록, 동적 지역 코드(`PlatformLocationCodes`), 통합 경력 조건(`CareerFilter`)에 대해 목록 크롤링을 병렬 실행합니다.
    #[tracing::instrument(skip(self), ret, err)]
    #[allow(clippy::result_large_err)]
    pub async fn crawl_all_platforms_with_filters(
        &self,
        keywords: &[String],
        locations: &PlatformLocationCodes,
        career: &crate::models::CareerFilter,
        trace_id: &str,
    ) -> Result<Vec<RawJobItem>, AppError> {
        self.crawl_all_platforms_with_filters_impl(keywords, locations, Some(career), trace_id)
            .await
    }

    #[allow(clippy::result_large_err)]
    async fn crawl_all_platforms_with_filters_impl(
        &self,
        keywords: &[String],
        locations: &PlatformLocationCodes,
        career: Option<&crate::models::CareerFilter>,
        trace_id: &str,
    ) -> Result<Vec<RawJobItem>, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        let filtered_keywords = filter_unique_keywords(keywords);
        if filtered_keywords.is_empty() {
            tracing::warn!(
                trace_id = %resolved_trace_id,
                "유효한 검색 키워드가 없어 3사 병렬 목록 크롤링을 건너뜁니다."
            );
            return Ok(Vec::new());
        }

        let saramin = SaraminCrawler::with_base_url(
            self.client.clone(),
            Arc::clone(&self.semaphore),
            &self.config.saramin_base_url,
        );
        let jobkorea = JobKoreaCrawler::with_base_url(
            self.client.clone(),
            Arc::clone(&self.semaphore),
            &self.config.jobkorea_base_url,
        );

        let mut tasks = Vec::with_capacity(filtered_keywords.len() * 2);
        for kw in &filtered_keywords {
            for (platform_name, target) in [
                ("SARAMIN", PlatformTarget::Saramin(&saramin)),
                ("JOBKOREA", PlatformTarget::JobKorea(&jobkorea)),
            ] {
                let keyword = kw.clone();
                let task_trace_id = resolved_trace_id.clone();
                tasks.push(async move {
                    let result = match target {
                        PlatformTarget::Saramin(crawler) => match career {
                            Some(career_filter) => {
                                crawler
                                    .fetch_list_with_filters(
                                        &keyword,
                                        locations,
                                        career_filter,
                                        &task_trace_id,
                                    )
                                    .await
                            }
                            None => {
                                crawler
                                    .fetch_list_with_locations(&keyword, locations, &task_trace_id)
                                    .await
                            }
                        },
                        PlatformTarget::JobKorea(crawler) => match career {
                            Some(career_filter) => {
                                crawler
                                    .fetch_list_with_filters(
                                        &keyword,
                                        locations,
                                        career_filter,
                                        &task_trace_id,
                                    )
                                    .await
                            }
                            None => {
                                crawler
                                    .fetch_list_with_locations(&keyword, locations, &task_trace_id)
                                    .await
                            }
                        },
                        PlatformTarget::Incruit(crawler) => {
                            crawler
                                .fetch_list_with_locations(&keyword, locations, &task_trace_id)
                                .await
                        }
                    };
                    (platform_name, keyword, result)
                });
            }
        }

        let results = futures_util::future::join_all(tasks).await;

        let mut combined = Vec::new();
        let mut success_count = 0usize;
        let mut last_err: Option<AppError> = None;

        for (platform_name, kw, result) in results {
            match result {
                Ok(items) => {
                    success_count += 1;
                    combined.extend(items);
                }
                Err(err) => {
                    tracing::error!(
                        trace_id = %resolved_trace_id,
                        platform = %platform_name,
                        keyword = %kw,
                        code = %err.to_response().code,
                        error = %err,
                        "플랫폼 목록 크롤링 실패 (결함 격리)"
                    );
                    last_err = Some(err);
                }
            }
        }

        if success_count > 0 {
            Ok(combined)
        } else {
            Err(last_err.unwrap_or_else(|| {
                AppError::Structured(AppErrorResponse::new(
                    AppDomain::Crawl,
                    UxTag::Error,
                    "NETWORK",
                    "모든 채용 플랫폼 목록 크롤링에 실패했습니다.",
                    &resolved_trace_id,
                ))
            }))
        }
    }

    /// 선별된 공고 목록(`target_jobs`)의 상세 페이지를 Lazy 병렬 수집해 `is_remote`와 `tech_tags`를 보강합니다.
    ///
    /// - 목적: RRF 1차 선별을 통과한 상위 공고에 대해서만 플랫폼별 상세 페이지(사람인 2차 폴백 포함)를 비동기로 조회하고,
    ///   개별 공고 상세 수집 실패 시 나머지 공고 보강 작업을 중단하지 않고 결함을 격리합니다.
    /// - 입력/인자: `target_jobs` - 상세 정보를 채워 넣을 가변 `JobPosting` 슬라이스, `trace_id` - 분산 추적 식별자
    /// - 반환값: 부분 보강이 완료된 후 `Ok(())`
    /// - 에러: 본 메서드는 개별 공고 오류를 로그로 격리하며 항상 `Ok(())`를 반환합니다(시그니처 일관성을 위해 `Result<(), AppError>` 유지)
    #[tracing::instrument(skip(self), ret, err)]
    #[allow(clippy::result_large_err)]
    pub async fn fetch_details_lazy(
        &self,
        target_jobs: &mut [JobPosting],
        trace_id: &str,
    ) -> Result<(), AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        if target_jobs.is_empty() {
            return Ok(());
        }

        let saramin = SaraminCrawler::with_base_url(
            self.client.clone(),
            Arc::clone(&self.semaphore),
            &self.config.saramin_base_url,
        );
        let jobkorea = JobKoreaCrawler::with_base_url(
            self.client.clone(),
            Arc::clone(&self.semaphore),
            &self.config.jobkorea_base_url,
        );

        let mut tasks = Vec::with_capacity(target_jobs.len());
        for (idx, job) in target_jobs.iter().enumerate() {
            let platform = job.platform.clone();
            let external_id = job.external_id.clone();
            let task_trace_id = resolved_trace_id.clone();
            let saramin_ref = &saramin;
            let jobkorea_ref = &jobkorea;

            tasks.push(async move {
                let detail_result = match platform.as_str() {
                    "SARAMIN" => Some(saramin_ref.fetch_detail(&external_id, &task_trace_id).await),
                    "JOBKOREA" => {
                        Some(jobkorea_ref.fetch_detail(&external_id, &task_trace_id).await)
                    }
                    "INCRUIT" => None,
                    _ => {
                        tracing::warn!(
                            trace_id = %task_trace_id,
                            platform = %platform,
                            external_id = %external_id,
                            "지원하지 않는 플랫폼 식별자이므로 상세 페이지 Lazy 크롤링을 건너뜁니다."
                        );
                        None
                    }
                };
                (idx, detail_result)
            });
        }

        let results = futures_util::future::join_all(tasks).await;
        for (idx, maybe_result) in results {
            let Some(result) = maybe_result else {
                continue;
            };
            match result {
                Ok(detail) => {
                    target_jobs[idx].is_remote = detail.is_remote;
                    target_jobs[idx].tech_tags = detail.tech_tags;
                    if let Some(count) = detail.applicants_count.filter(|c| *c > 0) {
                        if target_jobs[idx].applicants_count <= 0 {
                            target_jobs[idx].applicants_count = count;
                        }
                    }
                }
                Err(err) => {
                    tracing::error!(
                        trace_id = %resolved_trace_id,
                        platform = %target_jobs[idx].platform,
                        external_id = %target_jobs[idx].external_id,
                        code = %err.to_response().code,
                        error = %err,
                        "상세 페이지 Lazy 크롤링 실패 (결함 격리)"
                    );
                }
            }
        }

        Ok(())
    }
}

/// 입력 키워드 슬라이스에서 공백을 제거하고 빈 항목과 중복 키워드를 입력 순서를 유지하며 걸러냅니다.
///
/// - 목적: `["Rust", ""]` 또는 `["Rust", " Rust "]` 같은 혼합 입력으로 불필요하거나 실패가 확정된 크롤링 태스크가 생성되지 않도록 사전에 정제합니다.
/// - 입력/인자: `keywords` - 원본 검색 키워드 슬라이스
/// - 반환값: 앞뒤 공백이 제거되고 중복이 제거된 유효 키워드 `Vec<String>`
/// - 에러: 없음
fn filter_unique_keywords(keywords: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut unique = Vec::new();
    for raw in keywords {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let owned = trimmed.to_string();
        if seen.insert(owned.clone()) {
            unique.push(owned);
        }
    }
    unique
}

/// `CrawlConfig` 내 4개 플랫폼 기준 URL 중 하나라도 루프백 호스트를 가리키는지 판별합니다.
///
/// - 목적: `http_proxy` / `https_proxy` 환경 변수가 설정된 환경에서도 로컬 목 서버(`127.0.0.1`, `localhost`, `::1`, `[::1]`) 요청이 프록시를 경유해 `HTTP 400`으로 실패하지 않도록 `.no_proxy()` 적용 여부를 판단합니다.
/// - 입력/인자: `config` - 기준 URL 목록을 포함한 `CrawlConfig` 참조
/// - 반환값: 하나라도 루프백 호스트이면 `true`, 모두 외부 호스트이면 `false`
/// - 에러: 없음
fn has_loopback_base_url(config: &CrawlConfig) -> bool {
    [
        &config.saramin_base_url,
        &config.jobkorea_base_url,
        &config.incruit_search_base_url,
        &config.incruit_job_base_url,
    ]
    .iter()
    .filter_map(|raw_url| reqwest::Url::parse(raw_url.trim()).ok())
    .filter_map(|parsed| parsed.host_str().map(|host| host.to_ascii_lowercase()))
    .any(|host| matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1" | "[::1]"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;
    use std::time::Duration;

    use axum::extract::{RawQuery, State};
    use axum::http::{header, HeaderMap, StatusCode};
    use axum::response::Html as AxumHtml;
    use axum::routing::{get, post};
    use axum::Router;
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::EnvFilter;

    use crate::models::job::JobStatus;

    /// 동기 테스트에서 `tracing` 로그 출력을 메모리에 수집하기 위한 공유 버퍼 라이터.
    #[derive(Clone)]
    struct TestLogBuffer(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for TestLogBuffer {
        /// 바이트 슬라이스를 공유 로그 버퍼에 기록합니다.
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .expect("테스트 로그 버퍼 잠금 실패")
                .extend_from_slice(buf);
            Ok(buf.len())
        }

        /// 버퍼 플러시를 수행합니다.
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// 오케스트레이터 목 HTTP 서버를 `127.0.0.1:0`에 바인딩하고 `(base_url, JoinHandle)`을 반환합니다.
    async fn spawn_mock_server(app: Router) -> (String, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("오케스트레이터 목 서버 바인딩 실패");
        let addr = listener.local_addr().expect("로컬 주소 조회 실패");
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (format!("http://{addr}"), handle)
    }

    /// 즉시 닫힌 로컬 TCP 포트를 할당해 전체 네트워크 단절 테스트용 URL을 생성합니다.
    fn closed_local_base_url() -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("임시 포트 바인딩 실패");
        let addr = listener.local_addr().expect("로컬 주소 조회 실패");
        drop(listener);
        format!("http://{addr}")
    }

    /// 테스트용 `CrawlConfig`를 생성하여 3사 엔드포인트를 지정된 목 서버 주소로 연결합니다.
    fn mock_config(base_url: &str, max_concurrent_requests: usize, timeout: Duration) -> CrawlConfig {
        CrawlConfig {
            saramin_base_url: base_url.to_string(),
            jobkorea_base_url: base_url.to_string(),
            incruit_search_base_url: base_url.to_string(),
            incruit_job_base_url: base_url.to_string(),
            max_concurrent_requests,
            request_timeout: timeout,
        }
    }

    /// 테스트용 기본 `JobPosting` 레코드를 생성합니다.
    fn sample_job_posting(platform: &str, external_id: &str) -> JobPosting {
        JobPosting {
            id: None,
            platform: platform.to_string(),
            external_id: external_id.to_string(),
            profile_id: Some(1),
            company_name: format!("{platform}-테스트기업"),
            title: format!("{platform}-테스트공고-{external_id}"),
            detail_url: format!("https://example.invalid/{platform}/{external_id}"),
            deadline: None,
            applicants_count: 0,
            is_remote: 0,
            location: Some("서울".to_string()),
            tech_tags: Vec::new(),
            rrf_score: 0.5,
            match_score: 80,
            status: JobStatus::NEW,
            applied_at: None,
            created_at: None,
            updated_at: None,
        }
    }

    /// `CrawlConfig::clamped_concurrency()`가 허용 범위(`5..=8`) 밖의 값을 정확히 보정하는지 검증합니다.
    #[test]
    fn test_crawl_config_clamped_concurrency_bounds() {
        let mut cfg = CrawlConfig::default();
        assert_eq!(cfg.clamped_concurrency(), 6);

        for too_low in [0, 1, 4] {
            cfg.max_concurrent_requests = too_low;
            assert_eq!(cfg.clamped_concurrency(), 5);
        }
        for valid in 5..=8 {
            cfg.max_concurrent_requests = valid;
            assert_eq!(cfg.clamped_concurrency(), valid);
        }
        for too_high in [9, 16, 100] {
            cfg.max_concurrent_requests = too_high;
            assert_eq!(cfg.clamped_concurrency(), 8);
        }
    }

    /// 세마포어 동시성 제어: `max_concurrent_requests = 5`로 15개 동시 요청(5키워드 × 3사)을 전송할 때 최대 동시 처리량이 `2..=5` 범위로 제어됨을 검증합니다.
    #[tokio::test]
    async fn test_crawl_all_platforms_semaphore_bounds_in_flight_requests() {
        #[derive(Default)]
        struct ConcurrencyState {
            active: AtomicUsize,
            peak: AtomicUsize,
            total: AtomicUsize,
        }

        async fn tracked_handler(st: Arc<ConcurrencyState>) -> AxumHtml<&'static str> {
            let current = st.active.fetch_add(1, Ordering::SeqCst) + 1;
            st.peak.fetch_max(current, Ordering::SeqCst);
            st.total.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(100)).await;
            st.active.fetch_sub(1, Ordering::SeqCst);
            AxumHtml("<html><body></body></html>")
        }

        let state = Arc::new(ConcurrencyState::default());
        let app = Router::new()
            .route(
                "/zf_user/search",
                get(|State(st): State<Arc<ConcurrencyState>>| tracked_handler(st)),
            )
            .route(
                "/Recruit/Home/_GI_List/",
                post(|State(st): State<Arc<ConcurrencyState>>| tracked_handler(st)),
            )
            .route(
                "/list/search.asp",
                get(|State(st): State<Arc<ConcurrencyState>>| tracked_handler(st)),
            )
            .with_state(Arc::clone(&state));

        let (base_url, handle) = spawn_mock_server(app).await;
        let manager =
            CrawlManager::with_config(mock_config(&base_url, 5, Duration::from_secs(5)))
                .expect("CrawlManager 생성 실패");

        let keywords = vec![
            "Rust".to_string(),
            "TypeScript".to_string(),
            "Python".to_string(),
            "Go".to_string(),
            "Kotlin".to_string(),
        ];
        let items = manager
            .crawl_all_platforms(&keywords, "trace-semaphore-15")
            .await
            .expect("15개 병렬 요청은 정상 완료되어야 합니다");

        assert!(items.is_empty());
        assert_eq!(state.total.load(Ordering::SeqCst), 10);
        assert_eq!(state.active.load(Ordering::SeqCst), 0);

        let peak = state.peak.load(Ordering::SeqCst);
        assert!(
            (2..=5).contains(&peak),
            "동시 실행 피크({peak})는 세마포어 상한 5 이하, 병렬성 확인을 위해 2 이상이어야 합니다"
        );

        handle.abort();
    }

    /// 단일 플랫폼(인크루트) HTTP 500 장애 시 결함 격리, 혼합 키워드 중복 제거, `x-trace-id` 헤더 전파 및 `ERROR` 로그 출력을 동기 테스트로 검증합니다.
    #[test]
    fn test_crawl_all_platforms_fault_isolation_on_http_500_logs_error_and_dedups_keywords() {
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

        #[derive(Default)]
        struct FaultState {
            saramin_hits: AtomicUsize,
            jobkorea_hits: AtomicUsize,
            incruit_hits: AtomicUsize,
            saramin_trace: Mutex<Option<String>>,
            jobkorea_trace: Mutex<Option<String>>,
            incruit_trace: Mutex<Option<String>>,
        }

        let state = Arc::new(FaultState::default());

        let items = tracing::subscriber::with_default(subscriber, || {
            tracing::callsite::rebuild_interest_cache();
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("테스트 Tokio 런타임 생성 실패");

            rt.block_on(async {
                let app = Router::new()
                    .route(
                        "/zf_user/search",
                        get(|State(st): State<Arc<FaultState>>, headers: HeaderMap| async move {
                            st.saramin_hits.fetch_add(1, Ordering::SeqCst);
                            *st.saramin_trace.lock().expect("trace 잠금 실패") = headers
                                .get(trace_util::TRACE_ID_HEADER)
                                .and_then(|v| v.to_str().ok())
                                .map(str::to_string);
                            AxumHtml(include_str!("../../../fixtures/saramin_sample.html"))
                        }),
                    )
                    .route(
                        "/Recruit/Home/_GI_List/",
                        post(|State(st): State<Arc<FaultState>>, headers: HeaderMap| async move {
                            st.jobkorea_hits.fetch_add(1, Ordering::SeqCst);
                            *st.jobkorea_trace.lock().expect("trace 잠금 실패") = headers
                                .get(trace_util::TRACE_ID_HEADER)
                                .and_then(|v| v.to_str().ok())
                                .map(str::to_string);
                            (StatusCode::INTERNAL_SERVER_ERROR, "JobKorea 500")
                        }),
                    )
                    .route(
                        "/list/search.asp",
                        get(|State(st): State<Arc<FaultState>>, headers: HeaderMap| async move {
                            st.incruit_hits.fetch_add(1, Ordering::SeqCst);
                            *st.incruit_trace.lock().expect("trace 잠금 실패") = headers
                                .get(trace_util::TRACE_ID_HEADER)
                                .and_then(|v| v.to_str().ok())
                                .map(str::to_string);
                            (StatusCode::INTERNAL_SERVER_ERROR, "Incruit 500")
                        }),
                    )
                    .with_state(Arc::clone(&state));

                let (base_url, handle) = spawn_mock_server(app).await;
                let manager =
                    CrawlManager::with_config(mock_config(&base_url, 6, Duration::from_secs(5)))
                        .expect("CrawlManager 생성 실패");

                let mixed_keywords = vec![
                    "Rust".to_string(),
                    "  ".to_string(),
                    "Rust".to_string(),
                ];
                let res = manager
                    .crawl_all_platforms(&mixed_keywords, "trace-fault-500")
                    .await;
                handle.abort();
                res.expect("인크루트 500 장애에도 사람인·잡코리아 결과는 반환되어야 합니다")
            })
        });

        let sample_saramin = items
            .iter()
            .find(|item| item.platform == "SARAMIN")
            .expect("사람인 샘플 공고가 존재해야 합니다");
        println!(
            "SAMPLE_RAW_JOB_ITEMS_JSON={}",
            serde_json::to_string_pretty(&vec![sample_saramin])
                .expect("샘플 RawJobItem JSON 직렬화 실패")
        );

        assert!(items.iter().any(|item| item.platform == "SARAMIN"));
        assert!(!items.iter().any(|item| item.platform == "JOBKOREA"));
        assert!(!items.iter().any(|item| item.platform == "INCRUIT"));

        // 혼합 키워드 ["Rust", "  ", "Rust"] 정제/중복 제거로 활성 플랫폼(사람인·잡코리아)은 정확히 1회만 호출되며, 인크루트는 제외됩니다.
        assert_eq!(state.saramin_hits.load(Ordering::SeqCst), 1);
        assert_eq!(state.jobkorea_hits.load(Ordering::SeqCst), 1);
        assert_eq!(state.incruit_hits.load(Ordering::SeqCst), 0);

        assert_eq!(
            state
                .saramin_trace
                .lock()
                .expect("trace 잠금 실패")
                .as_deref(),
            Some("trace-fault-500")
        );
        assert_eq!(
            state
                .jobkorea_trace
                .lock()
                .expect("trace 잠금 실패")
                .as_deref(),
            Some("trace-fault-500")
        );

        let log_output = String::from_utf8(
            buffer
                .lock()
                .expect("테스트 로그 버퍼 잠금 실패")
                .clone(),
        )
        .expect("로그 출력은 UTF-8이어야 합니다");
        let error_lines: Vec<&str> = log_output
            .lines()
            .filter(|line| line.contains("[ERROR]"))
            .collect();
        assert!(
            error_lines.iter().any(|line| {
                line.contains("[trace-fault-500]") && line.contains("CRAWL_ERROR_NETWORK")
            }),
            "ERROR 로그에 trace_id와 CRAWL_ERROR_NETWORK가 포함되어야 합니다: {log_output}"
        );
    }

    /// 단일 플랫폼(인크루트) 타임아웃 시 `CRAWL_WARN_TIMEOUT` 에러 로그를 남기고 타 플랫폼 수집을 계속함을 동기 테스트로 검증합니다.
    #[test]
    fn test_crawl_all_platforms_fault_isolation_on_timeout_logs_timeout_code() {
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

        let items = tracing::subscriber::with_default(subscriber, || {
            tracing::callsite::rebuild_interest_cache();
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("테스트 Tokio 런타임 생성 실패");

            rt.block_on(async {
                let app = Router::new()
                    .route(
                        "/zf_user/search",
                        get(|| async move {
                            AxumHtml(include_str!("../../../fixtures/saramin_sample.html"))
                        }),
                    )
                    .route(
                        "/Recruit/Home/_GI_List/",
                        post(|| async move {
                            tokio::time::sleep(Duration::from_millis(400)).await;
                            AxumHtml("<html><body>too late</body></html>")
                        }),
                    )
                    .route(
                        "/list/search.asp",
                        get(|| async move {
                            tokio::time::sleep(Duration::from_millis(400)).await;
                            AxumHtml("<html><body>too late</body></html>")
                        }),
                    );

                let (base_url, handle) = spawn_mock_server(app).await;
                let manager = CrawlManager::with_config(mock_config(
                    &base_url,
                    6,
                    Duration::from_millis(100),
                ))
                .expect("CrawlManager 생성 실패");

                let res = manager
                    .crawl_all_platforms(&["Rust".to_string()], "trace-fault-timeout")
                    .await;
                handle.abort();
                res.expect("잡코리아 타임아웃에도 사람인 결과는 반환되어야 합니다")
            })
        });

        assert!(items.iter().any(|item| item.platform == "SARAMIN"));
        assert!(!items.iter().any(|item| item.platform == "JOBKOREA"));
        assert!(!items.iter().any(|item| item.platform == "INCRUIT"));

        let log_output = String::from_utf8(
            buffer
                .lock()
                .expect("테스트 로그 버퍼 잠금 실패")
                .clone(),
        )
        .expect("로그 출력은 UTF-8이어야 합니다");
        assert!(
            log_output.lines().any(|line| {
                line.contains("[ERROR]")
                    && line.contains("[trace-fault-timeout]")
                    && line.contains("CRAWL_WARN_TIMEOUT")
            }),
            "ERROR 로그에 trace_id와 CRAWL_WARN_TIMEOUT이 포함되어야 합니다: {log_output}"
        );
    }

    /// 3사 모든 엔드포인트가 연결 불가능한 경우 `crawl_all_platforms`가 패닉 없이 `CRAWL_ERROR_NETWORK`를 반환하고, 빈 키워드는 빈 벡터를 반환함을 검증합니다.
    #[tokio::test]
    async fn test_crawl_all_platforms_total_outage_and_blank_keywords() {
        let closed_url = closed_local_base_url();
        let manager =
            CrawlManager::with_config(mock_config(&closed_url, 6, Duration::from_secs(10)))
                .expect("CrawlManager 생성 실패");

        let empty_ok = manager
            .crawl_all_platforms(&["  ".to_string(), "".to_string()], "trace-blank-kw")
            .await
            .expect("유효 키워드가 없으면 Ok(vec![])를 반환해야 합니다");
        assert!(empty_ok.is_empty());

        let outage_err = manager
            .crawl_all_platforms(&["Rust".to_string()], "trace-total-outage")
            .await
            .expect_err("전체 플랫폼 단절 시 에러를 반환해야 합니다");
        assert_eq!(outage_err.to_response().code, "CRAWL_ERROR_NETWORK");
        assert_eq!(outage_err.to_response().trace_id, "trace-total-outage");
    }

    /// `fetch_details_lazy`가 3사 상세 페이지(사람인 2차 폴백, 잡코리아 픽스처+RSC, 인크루트 EUC-KR 바이트)를 병렬 보강하고 개별 공고 실패를 격리함을 검증합니다.
    #[tokio::test]
    async fn test_fetch_details_lazy_enriches_all_three_platforms_and_isolates_failures() {
        let app = Router::new()
            .route(
                "/zf_user/jobs/relay/view",
                get(|| async move {
                    AxumHtml(include_str!("../../../fixtures/detail_saramin_sample.html"))
                }),
            )
            .route(
                "/zf_user/jobs/relay/view-detail",
                get(|| async move {
                    AxumHtml(
                        r#"<html><body><div class="user_content">
                        [담당업무]
                        - Rust 및 PostgreSQL 기반 플랫폼 API 개발
                        - 풀재택 100% 원격근무 지원 포지션입니다.
                        </div></body></html>"#,
                    )
                }),
            )
            .route(
                "/Recruit/GI_Read/50232251",
                get(|| async move {
                    AxumHtml(include_str!("../../../fixtures/detail_jobkorea_sample.html"))
                }),
            )
            .route(
                "/Recruit/GI_Read/50232252",
                get(|| async move {
                    AxumHtml(
                        r#"<html><body><div data-jobview-section="recruitment_info">
                        - TypeScript 및 React 기반 웹 프론트엔드 개발
                        - 주 2일 재택근무 하이브리드 근무 제도를 운영합니다.
                        </div></body></html>"#,
                    )
                }),
            )
            .route(
                "/Recruit/GI_Read/999999",
                get(|| async move { (StatusCode::INTERNAL_SERVER_ERROR, "JobKorea 500") }),
            )
            .route(
                "/jobdb_info/jobpost.asp",
                get(|RawQuery(raw_query): RawQuery| async move {
                    let bytes = if raw_query.as_deref() == Some("job=2611240002145") {
                        let html = r#"<html><body><div class="jc_detail_view">
                        - Go 및 Kubernetes 기반 인프라 자동화, 풀재택 근무 가능
                        </div></body></html>"#;
                        let (cow, _, _) = encoding_rs::EUC_KR.encode(html);
                        cow.into_owned()
                    } else {
                        include_bytes!("../../../fixtures/detail_incruit_sample.html").to_vec()
                    };
                    assert!(
                        std::str::from_utf8(&bytes).is_err(),
                        "인크루트 상세 응답은 원시 EUC-KR 바이트여야 합니다"
                    );
                    (
                        StatusCode::OK,
                        [(header::CONTENT_TYPE, "text/html; charset=euc-kr")],
                        bytes,
                    )
                }),
            );

        let (base_url, handle) = spawn_mock_server(app).await;
        let manager =
            CrawlManager::with_config(mock_config(&base_url, 6, Duration::from_secs(5)))
                .expect("CrawlManager 생성 실패");

        // 빈 슬라이스 조기 반환 검증
        let mut empty_jobs: Vec<JobPosting> = Vec::new();
        manager
            .fetch_details_lazy(&mut empty_jobs, "trace-lazy-empty")
            .await
            .expect("빈 슬라이스 Lazy 상세 수집은 성공해야 합니다");

        let mut jobs = vec![
            sample_job_posting("SARAMIN", "55706180"),
            sample_job_posting("JOBKOREA", "50232251"),
            sample_job_posting("JOBKOREA", "50232252"),
            sample_job_posting("JOBKOREA", "999999"),
            sample_job_posting("INCRUIT", "2611240002144"),
            sample_job_posting("INCRUIT", "2611240002145"),
            sample_job_posting("UNKNOWN_PLATFORM", "111"),
        ];

        manager
            .fetch_details_lazy(&mut jobs, "trace-lazy-all")
            .await
            .expect("개별 공고 실패가 있어도 fetch_details_lazy는 Ok(())를 반환해야 합니다");

        // 0: 사람인 2차 폴백 보강 검증
        assert_eq!(jobs[0].is_remote, 2);
        assert!(jobs[0].tech_tags.contains(&"Rust".to_string()));
        assert!(jobs[0].tech_tags.contains(&"PostgreSQL".to_string()));

        // 1: 잡코리아 실측 픽스처 정상 완료 (패닉 없음)
        assert_eq!(jobs[1].is_remote, 0);

        // 2: 잡코리아 RSC 보강 검증
        assert_eq!(jobs[2].is_remote, 1);
        assert!(jobs[2].tech_tags.contains(&"TypeScript".to_string()));
        assert!(jobs[2].tech_tags.contains(&"React".to_string()));

        // 3: 실패한 잡코리아 공고(HTTP 500)는 초기 상태 유지 및 나머지 격리 확인
        assert_eq!(jobs[3].is_remote, 0);
        assert!(jobs[3].tech_tags.is_empty());

        // 4~5: 인크루트는 수집/상세 보강 대상에서 제외되어 초기값 유지
        assert_eq!(jobs[4].is_remote, 0);
        assert!(jobs[4].tech_tags.is_empty());
        assert_eq!(jobs[5].is_remote, 0);
        assert!(jobs[5].tech_tags.is_empty());

        // 6: 미지원 플랫폼은 초기값 유지
        assert_eq!(jobs[6].is_remote, 0);
        assert!(jobs[6].tech_tags.is_empty());

        println!(
            "SAMPLE_ENRICHED_JOB_POSTINGS_JSON={}",
            serde_json::to_string_pretty(&vec![&jobs[0], &jobs[4]])
                .expect("샘플 JobPosting JSON 직렬화 실패")
        );

        handle.abort();
    }
}
