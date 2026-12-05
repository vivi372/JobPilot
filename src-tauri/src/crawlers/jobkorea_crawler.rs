//! 잡코리아(JobKorea) AJAX POST 목록 및 공고 상세 페이지를 수집하는 크롤러 모듈.

use std::collections::HashSet;
use std::sync::Arc;

use scraper::{Html, Selector};
use tokio::sync::Semaphore;

use crate::crawlers::spike_detail_parser::{parse_jobkorea_detail_html, JobDetailParsed};
use crate::crawlers::spike_parser::{parse_jobkorea_html, RawJobItem};
use crate::crawlers::{
    execute_text_request, map_join_error, validate_non_empty_external_id,
};
use crate::helpers::location_helper::PlatformLocationCodes;
use crate::helpers::query_builder_helper::{
    build_jobkorea_form_payload_with_filters, build_jobkorea_form_payload_with_locations,
    build_jobkorea_list_url_with_base,
};
use crate::models::CareerFilter;
use crate::utils::error_util::AppError;
use crate::utils::trace_util;

/// 잡코리아 운영 기본 호스트 URL.
const JOBKOREA_DEFAULT_BASE_URL: &str = "https://www.jobkorea.co.kr";

/// 잡코리아 플랫폼 크롤링(AJAX POST 목록 및 상세 GET)을 수행하는 크롤러 구조체.
#[derive(Debug, Clone)]
#[allow(dead_code)] // Task 04 Milestone 2B(CrawlManager) 및 Task 05+에서 사용 예정
pub struct JobKoreaCrawler {
    /// HTTP 요청 전송에 사용하는 공유 비동기 클라이언트.
    client: reqwest::Client,
    /// 동시 요청 상한(5~8)을 제어하는 공유 세마포어.
    semaphore: Arc<Semaphore>,
    /// 잡코리아 기본 호스트 URL (테스트 시 로컬 목 서버 주소로 치환 가능).
    base_url: String,
}

#[allow(dead_code)] // Task 04 Milestone 2B(CrawlManager) 및 Task 05+에서 사용 예정
impl JobKoreaCrawler {
    /// 기본 잡코리아 운영 호스트(`https://www.jobkorea.co.kr`)를 대상으로 `JobKoreaCrawler`를 생성합니다.
    ///
    /// - 목적: 운영 환경에서 잡코리아 AJAX 목록 및 상세 페이지 수집을 수행하는 기본 크롤러를 초기화합니다.
    /// - 입력/인자: `client` - 공유 `reqwest::Client`, `semaphore` - 동시 요청 제어 세마포어(`Arc<Semaphore>`)
    /// - 반환값: 초기화된 `JobKoreaCrawler`
    /// - 에러: 없음
    pub fn new(client: reqwest::Client, semaphore: Arc<Semaphore>) -> Self {
        Self::with_base_url(client, semaphore, JOBKOREA_DEFAULT_BASE_URL)
    }

    /// 사용자 지정 기준 호스트 URL을 사용해 `JobKoreaCrawler`를 생성합니다.
    ///
    /// - 목적: 오프라인 테스트의 로컬 목 HTTP 서버 등 커스텀 호스트로 POST/GET 요청을 보낼 수 있도록 합니다.
    /// - 입력/인자: `client` - 공유 `reqwest::Client`, `semaphore` - 동시 요청 제어 세마포어, `base_url` - 기준 호스트 URL
    /// - 반환값: 지정된 `base_url`이 설정된 `JobKoreaCrawler`
    /// - 에러: 없음
    pub fn with_base_url(
        client: reqwest::Client,
        semaphore: Arc<Semaphore>,
        base_url: impl Into<String>,
    ) -> Self {
        Self {
            client,
            semaphore,
            base_url: base_url.into().trim().trim_end_matches('/').to_string(),
        }
    }

    /// 키워드로 잡코리아 `_GI_List` AJAX POST 요청을 전송하고 `spawn_blocking` 풀에서 HTML을 파싱합니다.
    ///
    /// - 목적: 결정적 Form-Data 페이로드(`condition[textinclude]`, `I000,B000` 등)로 공고 목록을 수집하고 CPU 바운드 파싱을 분리 실행합니다.
    /// - 입력/인자: `keyword` - 검색 키워드 문자열, `trace_id` - 분산 추적 식별자(공백 시 UUID 자동 발급)
    /// - 반환값: 추출된 잡코리아 `Vec<RawJobItem>`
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

    /// 키워드와 동적 지역 코드(`PlatformLocationCodes`)를 사용해 잡코리아 `_GI_List` AJAX POST 목록을 수집합니다.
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

        let endpoint = build_jobkorea_list_url_with_base(&self.base_url)?;
        let payload = build_jobkorea_form_payload_with_locations(keyword, locations)?;

        let html = execute_text_request(
            self.client
                .post(&endpoint)
                .header("X-Requested-With", "XMLHttpRequest")
                .header("Referer", "https://www.jobkorea.co.kr/Recruit/GI_List")
                .form(&payload),
            &self.semaphore,
            "잡코리아",
            &resolved_trace_id,
        )
        .await?;

        let spawn_trace_id = resolved_trace_id.clone();
        tokio::task::spawn_blocking(move || parse_jobkorea_html(&html, &spawn_trace_id))
            .await
            .map_err(|err| map_join_error(err, "잡코리아", &resolved_trace_id))?
    }

    /// 키워드, 동적 지역 코드(`PlatformLocationCodes`), 통합 경력 조건(`CareerFilter`)을 사용해 잡코리아 `_GI_List` AJAX POST 목록을 수집합니다.
    #[tracing::instrument(skip(self), ret, err)]
    #[allow(clippy::result_large_err)]
    pub async fn fetch_list_with_filters(
        &self,
        keyword: &str,
        locations: &PlatformLocationCodes,
        career: &CareerFilter,
        trace_id: &str,
    ) -> Result<Vec<RawJobItem>, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        let endpoint = build_jobkorea_list_url_with_base(&self.base_url)?;
        let payload = build_jobkorea_form_payload_with_filters(keyword, locations, career)?;

        let html = execute_text_request(
            self.client
                .post(&endpoint)
                .header("X-Requested-With", "XMLHttpRequest")
                .header("Referer", "https://www.jobkorea.co.kr/Recruit/GI_List")
                .form(&payload),
            &self.semaphore,
            "잡코리아",
            &resolved_trace_id,
        )
        .await?;

        let spawn_trace_id = resolved_trace_id.clone();
        tokio::task::spawn_blocking(move || parse_jobkorea_html(&html, &spawn_trace_id))
            .await
            .map_err(|err| map_join_error(err, "잡코리아", &resolved_trace_id))?
    }

    /// 공고 ID(`external_id`)로 잡코리아 상세 페이지를 수집하고 `spawn_blocking` 풀에서 파싱합니다.
    ///
    /// - 목적: `{base_url}/Recruit/GI_Read/{external_id}` 페이지를 비동기 수집한 뒤 Next.js RSC `data-jobview-section` 및 `JobPosting` JSON-LD를 통합 파싱합니다.
    /// - 입력/인자: `external_id` - 잡코리아 공고 번호(`gi_no`), `trace_id` - 분산 추적 식별자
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

        let trimmed_id = validate_non_empty_external_id(external_id, "잡코리아", &resolved_trace_id)?;
        let detail_url = format!(
            "{}/Recruit/GI_Read/{trimmed_id}",
            self.base_url.trim_end_matches('/')
        );

        let html = execute_text_request(
            self.client.get(&detail_url),
            &self.semaphore,
            "잡코리아",
            &resolved_trace_id,
        )
        .await?;

        let (first_parsed, iframe_src) = tokio::task::spawn_blocking(move || {
            let parsed = parse_jobkorea_detail_html(&html);
            let iframe_src = detect_jobkorea_detail_iframe(&html);
            (parsed, iframe_src)
        })
        .await
        .map_err(|err| map_join_error(err, "잡코리아", &resolved_trace_id))?;

        if first_parsed.is_fallback || first_parsed.tech_tags.is_empty() {
            let iframe_url = match iframe_src {
                Some(src) => resolve_jobkorea_iframe_url(&self.base_url, &src),
                None => format!(
                    "{}/Recruit/GI_Read_Comt_Ifrm?Gno={trimmed_id}",
                    self.base_url.trim_end_matches('/')
                ),
            };
            tracing::debug!(
                trace_id = %resolved_trace_id,
                external_id = %trimmed_id,
                iframe_url = %iframe_url,
                "잡코리아 상세 본문 iframe(GI_Read_Comt_Ifrm) 2차 수집을 수행합니다."
            );
            if let Ok(iframe_html) = execute_text_request(
                self.client.get(&iframe_url),
                &self.semaphore,
                "잡코리아",
                &resolved_trace_id,
            )
            .await
            {
                let second_parsed =
                    tokio::task::spawn_blocking(move || parse_jobkorea_detail_html(&iframe_html))
                        .await
                        .map_err(|err| map_join_error(err, "잡코리아", &resolved_trace_id))?;
                return Ok(merge_jobkorea_details(first_parsed, second_parsed));
            }
        }

        Ok(first_parsed)
    }
}

/// 잡코리아 상세 페이지 내 본문 iframe(`GI_Read_Comtn_View`, `#gib_frame` 등)의 `src`를 탐지합니다.
fn detect_jobkorea_detail_iframe(html: &str) -> Option<String> {
    let document = Html::parse_document(html);
    let selector = Selector::parse("iframe[src]").ok()?;
    for el in document.select(&selector) {
        let src = el.value().attr("src")?.trim();
        if src.is_empty() {
            continue;
        }
        let lower = src.to_ascii_lowercase();
        if lower.starts_with("about:") || lower.starts_with("javascript:") || lower.starts_with("data:") {
            continue;
        }
        let id_attr = el.value().attr("id").unwrap_or("").to_ascii_lowercase();
        if lower.contains("gi_read_comt")
            || lower.contains("comt_ifrm")
            || id_attr.contains("gib_frame")
        {
            return Some(src.to_string());
        }
    }
    None
}

/// 잡코리아 본문 iframe `src`를 기준 호스트 URL과 결합해 절대 요청 URL로 변환합니다.
fn resolve_jobkorea_iframe_url(base_url: &str, src: &str) -> String {
    let trimmed_base = base_url.trim().trim_end_matches('/');
    let trimmed_src = src.trim();
    if trimmed_src.starts_with("http://") || trimmed_src.starts_with("https://") {
        // 운영 호스트 URL이 목 서버 테스트에서도 동작하도록 경로+쿼리를 base_url에 재결합하지 않고 그대로 반환
        return trimmed_src.to_string();
    }
    if trimmed_src.starts_with("//") {
        return format!("https:{trimmed_src}");
    }
    if trimmed_src.starts_with('/') {
        return format!("{trimmed_base}{trimmed_src}");
    }
    format!("{trimmed_base}/{trimmed_src}")
}

/// 잡코리아 1차 페이지와 2차 본문 iframe 파싱 결과를 병합합니다.
fn merge_jobkorea_details(first: JobDetailParsed, second: JobDetailParsed) -> JobDetailParsed {
    let mut seen_tags = HashSet::new();
    let mut merged_tags = Vec::new();
    for tag in first
        .tech_tags
        .into_iter()
        .chain(second.tech_tags.iter().cloned())
    {
        if seen_tags.insert(tag.clone()) {
            merged_tags.push(tag);
        }
    }

    let is_remote = if second.is_remote != 0 {
        second.is_remote
    } else {
        first.is_remote
    };
    let main_tasks = second.main_tasks.or(first.main_tasks);
    let qualifications = second.qualifications.or(first.qualifications);
    let preferred_skills = second.preferred_skills.or(first.preferred_skills);
    let has_content = !second.is_fallback || !merged_tags.is_empty() || main_tasks.is_some();

    JobDetailParsed {
        is_remote,
        tech_tags: merged_tags,
        main_tasks,
        qualifications,
        preferred_skills,
        is_external_apply: first.is_external_apply || second.is_external_apply,
        is_fallback: first.is_fallback && second.is_fallback && !has_content,
        applicants_count: first.applicants_count.or(second.applicants_count),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::time::Duration;

    use axum::extract::State;
    use axum::http::{HeaderMap, StatusCode};
    use axum::response::Html as AxumHtml;
    use axum::routing::{get, post};
    use axum::Router;

    /// 잡코리아 목 HTTP 서버를 `127.0.0.1:0`에 바인딩하고 `(base_url, JoinHandle)`을 반환합니다.
    async fn spawn_mock_server(app: Router) -> (String, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("잡코리아 목 서버 바인딩 실패");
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

    /// 잡코리아 `fetch_list`가 POST Form-Data와 `x-trace-id` 헤더를 전송하고 `fixtures/jobkorea_sample.html`을 파싱하는지 검증합니다.
    #[tokio::test]
    async fn test_jobkorea_fetch_list_sends_form_payload_trace_header_and_parses_fixture() {
        #[derive(Default)]
        struct PostState {
            captured_trace: Mutex<Option<String>>,
            captured_form_pairs: Mutex<Vec<(String, String)>>,
        }

        let state = Arc::new(PostState::default());
        let app = Router::new()
            .route(
                "/Recruit/Home/_GI_List/",
                post(
                    |State(st): State<Arc<PostState>>, headers: HeaderMap, body: String| async move {
                        *st.captured_trace.lock().expect("trace 잠금 실패") = headers
                            .get(trace_util::TRACE_ID_HEADER)
                            .and_then(|v| v.to_str().ok())
                            .map(str::to_string);
                        let parsed = reqwest::Url::parse(&format!("https://example.invalid/?{body}"))
                            .expect("Form-Data 본문 파싱 실패");
                        let pairs = parsed
                            .query_pairs()
                            .map(|(k, v)| (k.into_owned(), v.into_owned()))
                            .collect();
                        *st.captured_form_pairs.lock().expect("form 잠금 실패") = pairs;
                        AxumHtml(include_str!("../../../fixtures/jobkorea_sample.html"))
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
            JobKoreaCrawler::with_base_url(client, Arc::new(Semaphore::new(5)), &base_url);

        let items = crawler
            .fetch_list("  백엔드 개발자  ", "trace-jk-list-01")
            .await
            .expect("잡코리아 목록 수집은 성공해야 합니다");

        assert!(items.len() >= 10, "최소 10건 이상 수집되어야 합니다");
        assert!(items.iter().all(|item| item.platform == "JOBKOREA"));
        assert_eq!(
            state
                .captured_trace
                .lock()
                .expect("trace 잠금 실패")
                .as_deref(),
            Some("trace-jk-list-01")
        );
        assert_eq!(
            *state.captured_form_pairs.lock().expect("form 잠금 실패"),
            vec![
                ("condition[textinclude]".to_string(), "백엔드 개발자".to_string()),
                ("condition[local]".to_string(), "I000,B000".to_string()),
                ("condition[career]".to_string(), "1".to_string()),
                ("condition[jobtype]".to_string(), "1".to_string()),
                ("order".to_string(), "20".to_string()),
                ("pagesize".to_string(), "40".to_string()),
            ]
        );

        handle.abort();
    }

    /// 잡코리아 `fetch_detail`이 실측 픽스처(`detail_jobkorea_sample.html`)와 RSC/JSON-LD 기반 기술스택·재택 정보를 정확히 파싱하는지 검증합니다.
    #[tokio::test]
    async fn test_jobkorea_fetch_detail_parses_fixture_and_rich_rsc_details() {
        let app = Router::new()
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
                        r#"<html><body>
                        <div data-jobview-section="recruitment_info">
                            [담당업무]
                            - TypeScript 및 React 기반 웹 서비스 개발
                            - 주 2일 재택근무 하이브리드 근무 운영
                        </div>
                        <div data-jobview-section="qualification">
                            [자격요건]
                            - Node.js 또는 NestJS 프로젝트 경험
                        </div>
                        </body></html>"#,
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
            JobKoreaCrawler::with_base_url(client, Arc::new(Semaphore::new(5)), &base_url);

        let fixture_detail = crawler
            .fetch_detail("50232251", "trace-jk-detail-01")
            .await
            .expect("잡코리아 실측 상세 픽스처 파싱 성공");
        assert!(fixture_detail.main_tasks.is_some());
        assert!(!fixture_detail.is_external_apply);

        let rich_detail = crawler
            .fetch_detail("50232252", "trace-jk-detail-02")
            .await
            .expect("잡코리아 리치 상세 파싱 성공");
        assert_eq!(rich_detail.is_remote, 1);
        assert!(rich_detail.tech_tags.contains(&"TypeScript".to_string()));
        assert!(rich_detail.tech_tags.contains(&"React".to_string()));
        assert!(rich_detail.tech_tags.contains(&"Node.js".to_string()));
        assert!(rich_detail.tech_tags.contains(&"NestJS".to_string()));

        handle.abort();
    }

    /// 잡코리아 크롤러의 네트워크 단절(`CRAWL_ERROR_NETWORK`), HTTP 429(`CRAWL_WARN_THROTTLED`), 타임아웃(`CRAWL_WARN_TIMEOUT`), 빈 ID(`CRAWL_WARN_PARSE_FAILED`)를 검증합니다.
    #[tokio::test]
    async fn test_jobkorea_error_codes_network_throttled_timeout_and_empty_id() {
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(10))
            .build()
            .expect("HTTP 클라이언트 생성 실패");
        let closed_crawler = JobKoreaCrawler::with_base_url(
            client.clone(),
            Arc::new(Semaphore::new(5)),
            closed_local_base_url(),
        );

        let empty_err = closed_crawler
            .fetch_detail("", "trace-jk-empty")
            .await
            .expect_err("빈 external_id는 실패해야 합니다");
        assert_eq!(empty_err.to_response().code, "CRAWL_WARN_PARSE_FAILED");

        let net_err = closed_crawler
            .fetch_list("Rust", "trace-jk-net")
            .await
            .expect_err("닫힌 포트는 네트워크 에러를 반환해야 합니다");
        assert_eq!(net_err.to_response().code, "CRAWL_ERROR_NETWORK");

        let app = Router::new()
            .route(
                "/Recruit/Home/_GI_List/",
                post(|| async move { (StatusCode::TOO_MANY_REQUESTS, "Rate limited") }),
            )
            .route(
                "/Recruit/GI_Read/777",
                get(|| async move {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    AxumHtml("<html><body>delayed</body></html>")
                }),
            );
        let (base_url, handle) = spawn_mock_server(app).await;

        let throttled_err =
            JobKoreaCrawler::with_base_url(client, Arc::new(Semaphore::new(5)), &base_url)
                .fetch_list("Rust", "trace-jk-429")
                .await
                .expect_err("HTTP 429는 CRAWL_WARN_THROTTLED를 반환해야 합니다");
        assert_eq!(throttled_err.to_response().code, "CRAWL_WARN_THROTTLED");

        let fast_timeout_client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_millis(80))
            .build()
            .expect("타임아웃 클라이언트 생성 실패");
        let timeout_err = JobKoreaCrawler::with_base_url(
            fast_timeout_client,
            Arc::new(Semaphore::new(5)),
            &base_url,
        )
        .fetch_detail("777", "trace-jk-timeout")
        .await
        .expect_err("지연 응답은 CRAWL_WARN_TIMEOUT을 반환해야 합니다");
        assert_eq!(timeout_err.to_response().code, "CRAWL_WARN_TIMEOUT");

        handle.abort();
    }

    /// 잡코리아 상세 페이지에 `GI_Read_Comtn_View` iframe이 포함된 경우 2차 요청으로 기술 스택을 추출하는지 검증합니다.
    #[tokio::test]
    async fn test_jobkorea_fetch_detail_follows_comtn_view_iframe_fallback() {
        let app = Router::new()
            .route(
                "/Recruit/GI_Read/55555",
                get(|| async move {
                    AxumHtml(
                        r#"<html><body>
                            <header data-slot="gnb-header"></header>
                            <div id="details-section">
                                <iframe id="gib_frame" src="/Recruit/GI_Read_Comtn_View?Gno=55555"></iframe>
                            </div>
                        </body></html>"#,
                    )
                }),
            )
            .route(
                "/Recruit/GI_Read_Comtn_View",
                get(|| async move {
                    AxumHtml(
                        r#"<html><body>
                            <div class="detail_wrap">
                                [담당업무]
                                - TypeScript, React, Next.js 기반 웹 프론트엔드 개발 및 운영
                                [우대사항]
                                - TailwindCSS, GraphQL 경험자 우대
                            </div>
                        </body></html>"#,
                    )
                }),
            );

        let (base_url, handle) = spawn_mock_server(app).await;
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .expect("HTTP 클라이언트 생성 실패");
        let crawler = JobKoreaCrawler::with_base_url(client, Arc::new(Semaphore::new(5)), &base_url);

        let detail = crawler
            .fetch_detail("55555", "trace-jk-iframe")
            .await
            .expect("잡코리아 iframe 2차 폴백 상세 조회 성공");

        assert!(detail.tech_tags.contains(&"TypeScript".to_string()));
        assert!(detail.tech_tags.contains(&"React".to_string()));
        assert!(detail.tech_tags.contains(&"Next.js".to_string()));
        assert!(!detail.is_fallback);

        handle.abort();
    }
}
