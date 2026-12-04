//! 인크루트(Incruit) EUC-KR 기반 채용 공고 목록 및 상세 페이지를 수집하는 크롤러 모듈.

use std::sync::Arc;

use tokio::sync::Semaphore;

use crate::crawlers::spike_detail_parser::{parse_incruit_detail_bytes, JobDetailParsed};
use crate::crawlers::spike_parser::{decode_incruit_bytes, parse_incruit_html, RawJobItem};
use crate::crawlers::{
    execute_bytes_request, map_join_error, validate_non_empty_external_id,
};
use crate::helpers::location_helper::PlatformLocationCodes;
use crate::helpers::query_builder_helper::{
    build_incruit_search_url_with_base, build_incruit_search_url_with_locations,
};
use crate::utils::error_util::AppError;
use crate::utils::trace_util;

/// 인크루트 검색 운영 기본 호스트 URL.
const INCRUIT_DEFAULT_SEARCH_BASE_URL: &str = "https://search.incruit.com";
/// 인크루트 공고 상세 운영 기본 호스트 URL.
const INCRUIT_DEFAULT_JOB_BASE_URL: &str = "https://job.incruit.com";

/// 인크루트 플랫폼 크롤링(EUC-KR 바이트 수신 및 목록·상세 GET)을 수행하는 크롤러 구조체.
#[derive(Debug, Clone)]
#[allow(dead_code)] // Task 04 Milestone 2B(CrawlManager) 및 Task 05+에서 사용 예정
pub struct IncruitCrawler {
    /// HTTP 요청 전송에 사용하는 공유 비동기 클라이언트.
    client: reqwest::Client,
    /// 동시 요청 상한(5~8)을 제어하는 공유 세마포어.
    semaphore: Arc<Semaphore>,
    /// 인크루트 검색 호스트 기준 URL (`https://search.incruit.com` 또는 테스트용 목 서버 URL).
    search_base_url: String,
    /// 인크루트 상세 공고 호스트 기준 URL (`https://job.incruit.com` 또는 테스트용 목 서버 URL).
    job_base_url: String,
}

#[allow(dead_code)] // Task 04 Milestone 2B(CrawlManager) 및 Task 05+에서 사용 예정
impl IncruitCrawler {
    /// 기본 인크루트 운영 호스트(`search.incruit.com`, `job.incruit.com`)를 대상으로 `IncruitCrawler`를 생성합니다.
    ///
    /// - 목적: 운영 환경에서 인크루트 검색 목록과 상세 페이지 수집을 수행하는 기본 크롤러를 초기화합니다.
    /// - 입력/인자: `client` - 공유 `reqwest::Client`, `semaphore` - 동시 요청 제어 세마포어(`Arc<Semaphore>`)
    /// - 반환값: 초기화된 `IncruitCrawler`
    /// - 에러: 없음
    pub fn new(client: reqwest::Client, semaphore: Arc<Semaphore>) -> Self {
        Self::with_base_urls(
            client,
            semaphore,
            INCRUIT_DEFAULT_SEARCH_BASE_URL,
            INCRUIT_DEFAULT_JOB_BASE_URL,
        )
    }

    /// 사용자 지정 검색/상세 기준 URL을 사용해 `IncruitCrawler`를 생성합니다.
    ///
    /// - 목적: 오프라인 테스트 시 검색 서버와 상세 서버를 각각 로컬 목 HTTP 서버로 지정할 수 있도록 합니다.
    /// - 입력/인자: `client` - 공유 `reqwest::Client`, `semaphore` - 동시 요청 제어 세마포어, `search_base_url` - 검색 호스트 URL, `job_base_url` - 상세 호스트 URL
    /// - 반환값: 지정된 기준 URL이 설정된 `IncruitCrawler`
    /// - 에러: 없음
    pub fn with_base_urls(
        client: reqwest::Client,
        semaphore: Arc<Semaphore>,
        search_base_url: impl Into<String>,
        job_base_url: impl Into<String>,
    ) -> Self {
        Self {
            client,
            semaphore,
            search_base_url: search_base_url
                .into()
                .trim()
                .trim_end_matches('/')
                .to_string(),
            job_base_url: job_base_url
                .into()
                .trim()
                .trim_end_matches('/')
                .to_string(),
        }
    }

    /// 키워드로 인크루트 검색 페이지를 원시 바이트로 수집하고 `spawn_blocking`에서 EUC-KR 디코딩 후 파싱합니다.
    ///
    /// - 목적: `EUC-KR` 응답의 한글 손상을 방지하기 위해 `.text()` 대신 `.bytes()`로 원시 바이트를 수신하고,
    ///   세마포어 퍼밋 해제 후 `decode_incruit_bytes` + `parse_incruit_html`을 `spawn_blocking` 풀에서 실행합니다.
    /// - 입력/인자: `keyword` - 검색 키워드 문자열, `trace_id` - 분산 추적 식별자(공백 시 UUID 자동 발급)
    /// - 반환값: 추출된 인크루트 `Vec<RawJobItem>`
    /// - 에러: 빈 키워드/잘못된 URL(`SYSTEM_FIELD_*`), 타임아웃(`CRAWL_WARN_TIMEOUT`), 429(`CRAWL_WARN_THROTTLED`), 네트워크 오류(`CRAWL_ERROR_NETWORK`), 파싱 실패(`CRAWL_WARN_PARSE_FAILED`)
    #[tracing::instrument(skip(self), ret, err)]
    #[allow(clippy::result_large_err)]
    pub async fn fetch_list(
        &self,
        keyword: &str,
        trace_id: &str,
    ) -> Result<Vec<RawJobItem>, AppError> {
        self.fetch_list_with_locations(
            keyword,
            &PlatformLocationCodes::default_seoul_gyeonggi(),
            trace_id,
        )
        .await
    }

    /// 키워드와 동적 지역 코드(`PlatformLocationCodes`)를 사용해 인크루트 검색 목록을 수집합니다.
    #[tracing::instrument(skip(self), ret, err)]
    #[allow(clippy::result_large_err)]
    pub async fn fetch_list_with_locations(
        &self,
        keyword: &str,
        locations: &PlatformLocationCodes,
        trace_id: &str,
    ) -> Result<Vec<RawJobItem>, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        let search_base = format!(
            "{}/list/search.asp",
            self.search_base_url.trim_end_matches('/')
        );
        let url = if *locations == PlatformLocationCodes::default_seoul_gyeonggi() {
            build_incruit_search_url_with_base(&search_base, keyword)?
        } else {
            build_incruit_search_url_with_locations(&search_base, keyword, locations)?
        };

        // 인크루트는 EUC-KR 응답을 UTF-8 헤더 없이 반환할 수 있으므로 반드시 원시 바이트로 읽습니다.
        let bytes = execute_bytes_request(
            self.client.get(&url),
            &self.semaphore,
            "인크루트",
            &resolved_trace_id,
        )
        .await?;

        let spawn_trace_id = resolved_trace_id.clone();
        tokio::task::spawn_blocking(move || {
            let html = decode_incruit_bytes(&bytes);
            parse_incruit_html(&html, &spawn_trace_id)
        })
        .await
        .map_err(|err| map_join_error(err, "인크루트", &resolved_trace_id))?
    }

    /// 공고 ID(`external_id`)로 인크루트 상세 페이지를 원시 바이트로 수집하고 `spawn_blocking` 풀에서 파싱합니다.
    ///
    /// - 목적: `{job_base_url}/jobdb_info/jobpost.asp?job={external_id}`를 `.bytes()`로 수신한 뒤 `parse_incruit_detail_bytes`로 EUC-KR 디코딩·iframe/`JobPosting` 메타 폴백 파싱을 수행합니다.
    /// - 입력/인자: `external_id` - 인크루트 공고 번호(`job` 파라미터), `trace_id` - 분산 추적 식별자
    /// - 반환값: 추출된 `JobDetailParsed`
    /// - 에러: 빈 `external_id`(`CRAWL_WARN_PARSE_FAILED`), 타임아웃·429·네트워크 오류, 파싱 태스크 조인 오류
    #[tracing::instrument(skip(self), ret, err)]
    #[allow(clippy::result_large_err)]
    pub async fn fetch_detail(
        &self,
        external_id: &str,
        trace_id: &str,
    ) -> Result<JobDetailParsed, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        let trimmed_id = validate_non_empty_external_id(external_id, "인크루트", &resolved_trace_id)?;
        let detail_url = format!(
            "{}/jobdb_info/jobpost.asp?job={trimmed_id}",
            self.job_base_url.trim_end_matches('/')
        );

        let bytes = execute_bytes_request(
            self.client.get(&detail_url),
            &self.semaphore,
            "인크루트",
            &resolved_trace_id,
        )
        .await?;

        tokio::task::spawn_blocking(move || parse_incruit_detail_bytes(&bytes))
            .await
            .map_err(|err| map_join_error(err, "인크루트", &resolved_trace_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::time::Duration;

    use axum::extract::{RawQuery, State};
    use axum::http::{header, HeaderMap, StatusCode};
    use axum::routing::get;
    use axum::Router;

    /// UTF-8 HTML 문자열을 실제 비UTF-8 원시 EUC-KR 바이트 벡터로 인코딩합니다.
    fn encode_as_raw_euc_kr(utf8_html: &str) -> Vec<u8> {
        let (cow, _, _) = encoding_rs::EUC_KR.encode(utf8_html);
        let bytes = cow.into_owned();
        assert!(
            std::str::from_utf8(&bytes).is_err(),
            "인코딩된 인크루트 응답은 UTF-8이 아닌 원시 EUC-KR 바이트여야 합니다"
        );
        bytes
    }

    /// 인크루트 목 HTTP 서버를 `127.0.0.1:0`에 바인딩하고 `(base_url, JoinHandle)`을 반환합니다.
    async fn spawn_mock_server(app: Router) -> (String, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("인크루트 목 서버 바인딩 실패");
        let addr = listener.local_addr().expect("로컬 주소 조회 실패");
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (format!("http://{addr}"), handle)
    }

    /// 즉시 닫힌 로컬 TCP 포트를 할당해 네트워크 연결 실패 테스트용 URL을 생성합니다.
    fn closed_local_base_url() -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("임시 포트 바인딩 실패");
        let addr = listener.local_addr().expect("로컬 주소 조회 실패");
        drop(listener);
        format!("http://{addr}")
    }

    /// 인크루트 `fetch_list`가 원시 EUC-KR 바이트 응답을 깨짐 없이 디코딩하고 중복 `rgn2` 쿼리와 `x-trace-id` 헤더를 전파하는지 검증합니다.
    #[tokio::test]
    async fn test_incruit_fetch_list_decodes_raw_euc_kr_and_preserves_duplicate_rgn2() {
        #[derive(Default)]
        struct SearchState {
            captured_trace: Mutex<Option<String>>,
            captured_raw_query: Mutex<Option<String>>,
        }

        let state = Arc::new(SearchState::default());
        let app = Router::new()
            .route(
                "/list/search.asp",
                get(
                    |State(st): State<Arc<SearchState>>,
                     headers: HeaderMap,
                     RawQuery(raw_query): RawQuery| async move {
                        *st.captured_trace.lock().expect("trace 잠금 실패") = headers
                            .get(trace_util::TRACE_ID_HEADER)
                            .and_then(|v| v.to_str().ok())
                            .map(str::to_string);
                        *st.captured_raw_query.lock().expect("query 잠금 실패") = raw_query;
                        let euc_kr_bytes =
                            include_bytes!("../../../fixtures/incruit_sample.html").to_vec();
                        assert!(
                            std::str::from_utf8(&euc_kr_bytes).is_err(),
                            "인크루트 목록 픽스처는 UTF-8이 아닌 원시 EUC-KR 바이트여야 합니다"
                        );
                        (
                            StatusCode::OK,
                            [(header::CONTENT_TYPE, "text/html; charset=euc-kr")],
                            euc_kr_bytes,
                        )
                    },
                ),
            )
            .with_state(Arc::clone(&state));

        let (base_url, handle) = spawn_mock_server(app).await;
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .expect("HTTP 클라이언트 생성 실패");
        let crawler =
            IncruitCrawler::with_base_urls(client, Arc::new(Semaphore::new(5)), &base_url, &base_url);

        let items = crawler
            .fetch_list("백엔드", "trace-incruit-list-01")
            .await
            .expect("인크루트 원시 EUC-KR 목록 수집은 성공해야 합니다");

        assert!(items.len() >= 10, "최소 10건 이상 파싱되어야 합니다");
        assert!(items.iter().all(|item| item.platform == "INCRUIT"));
        assert!(
            items.iter().any(|item| !item.title.contains('\u{FFFD}')),
            "한글 제목이 대체 문자 없이 복원되어야 합니다"
        );
        assert_eq!(
            state
                .captured_trace
                .lock()
                .expect("trace 잠금 실패")
                .as_deref(),
            Some("trace-incruit-list-01")
        );
        let raw_query = state
            .captured_raw_query
            .lock()
            .expect("query 잠금 실패")
            .clone()
            .unwrap_or_default();
        assert!(
            raw_query.contains("rgn2=18&rgn2=11"),
            "중복 rgn2 파라미터가 보존되어야 합니다: {raw_query}"
        );

        handle.abort();
    }

    /// 인크루트 `fetch_detail`이 원시 EUC-KR 바이트(`detail_incruit_sample.html` 및 풀재택 샘플)를 손실 없이 파싱하는지 검증합니다.
    #[tokio::test]
    async fn test_incruit_fetch_detail_decodes_raw_euc_kr_fixture_and_remote_tags() {
        let app = Router::new().route(
            "/jobdb_info/jobpost.asp",
            get(|RawQuery(raw_query): RawQuery| async move {
                let euc_kr_bytes = if raw_query.as_deref() == Some("job=2611240002145") {
                    encode_as_raw_euc_kr(
                        r#"<html><body><div class="jc_detail_view">
                        [담당업무]
                        - Java 및 Spring Boot 기반 분산 시스템 개발
                        - Docker 컨테이너 배포 및 100% 원격근무 풀재택 지원
                        </div></body></html>"#,
                    )
                } else {
                    let bytes =
                        include_bytes!("../../../fixtures/detail_incruit_sample.html").to_vec();
                    assert!(
                        std::str::from_utf8(&bytes).is_err(),
                        "인크루트 상세 픽스처는 UTF-8이 아닌 원시 EUC-KR 바이트여야 합니다"
                    );
                    bytes
                };
                (
                    StatusCode::OK,
                    [(header::CONTENT_TYPE, "application/octet-stream")],
                    euc_kr_bytes,
                )
            }),
        );

        let (base_url, handle) = spawn_mock_server(app).await;
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .expect("HTTP 클라이언트 생성 실패");
        let crawler =
            IncruitCrawler::with_base_urls(client, Arc::new(Semaphore::new(5)), &base_url, &base_url);

        let fixture_detail = crawler
            .fetch_detail("2611240002144", "trace-incruit-detail-01")
            .await
            .expect("인크루트 EUC-KR 실측 상세 수집 성공");
        assert!(
            fixture_detail.tech_tags.contains(&"Python".to_string()),
            "Python 기술 스택이 추출되어야 합니다: {:?}",
            fixture_detail.tech_tags
        );
        assert!(fixture_detail.main_tasks.is_some() || fixture_detail.qualifications.is_some());

        let remote_detail = crawler
            .fetch_detail("2611240002145", "trace-incruit-detail-02")
            .await
            .expect("인크루트 EUC-KR 풀재택 상세 수집 성공");
        assert_eq!(remote_detail.is_remote, 2);
        assert!(remote_detail.tech_tags.contains(&"Java".to_string()));
        assert!(remote_detail.tech_tags.contains(&"Spring".to_string()));
        assert!(remote_detail.tech_tags.contains(&"Docker".to_string()));

        handle.abort();
    }

    /// 인크루트 크롤러의 네트워크 단절(`CRAWL_ERROR_NETWORK`), HTTP 429(`CRAWL_WARN_THROTTLED`), 타임아웃(`CRAWL_WARN_TIMEOUT`), 빈 ID(`CRAWL_WARN_PARSE_FAILED`)를 검증합니다.
    #[tokio::test]
    async fn test_incruit_error_codes_network_throttled_timeout_and_empty_id() {
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(10))
            .build()
            .expect("HTTP 클라이언트 생성 실패");
        let closed_url = closed_local_base_url();
        let closed_crawler = IncruitCrawler::with_base_urls(
            client.clone(),
            Arc::new(Semaphore::new(5)),
            &closed_url,
            &closed_url,
        );

        let empty_err = closed_crawler
            .fetch_detail("\t ", "trace-incruit-empty")
            .await
            .expect_err("빈 external_id는 실패해야 합니다");
        assert_eq!(empty_err.to_response().code, "CRAWL_WARN_PARSE_FAILED");

        let net_err = closed_crawler
            .fetch_list("Rust", "trace-incruit-net")
            .await
            .expect_err("닫힌 포트는 네트워크 에러를 반환해야 합니다");
        assert_eq!(net_err.to_response().code, "CRAWL_ERROR_NETWORK");

        let app = Router::new()
            .route(
                "/list/search.asp",
                get(|| async move { (StatusCode::TOO_MANY_REQUESTS, "Throttled") }),
            )
            .route(
                "/jobdb_info/jobpost.asp",
                get(|| async move {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    "<html><body>delayed</body></html>"
                }),
            );
        let (base_url, handle) = spawn_mock_server(app).await;

        let throttled_err = IncruitCrawler::with_base_urls(
            client,
            Arc::new(Semaphore::new(5)),
            &base_url,
            &base_url,
        )
        .fetch_list("Rust", "trace-incruit-429")
        .await
        .expect_err("HTTP 429는 CRAWL_WARN_THROTTLED를 반환해야 합니다");
        assert_eq!(throttled_err.to_response().code, "CRAWL_WARN_THROTTLED");

        let fast_timeout_client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_millis(80))
            .build()
            .expect("타임아웃 클라이언트 생성 실패");
        let timeout_err = IncruitCrawler::with_base_urls(
            fast_timeout_client,
            Arc::new(Semaphore::new(5)),
            &base_url,
            &base_url,
        )
        .fetch_detail("999", "trace-incruit-timeout")
        .await
        .expect_err("지연 응답은 CRAWL_WARN_TIMEOUT을 반환해야 합니다");
        assert_eq!(timeout_err.to_response().code, "CRAWL_WARN_TIMEOUT");

        handle.abort();
    }
}
