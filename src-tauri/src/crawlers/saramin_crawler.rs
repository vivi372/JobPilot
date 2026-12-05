//! 사람인(Saramin) 채용 공고 목록 및 `view-detail` 2차 폴백 상세 페이지를 수집하는 크롤러 모듈.

use std::collections::HashSet;
use std::sync::Arc;

use scraper::{Html, Selector};
use tokio::sync::Semaphore;

use crate::crawlers::spike_detail_parser::{parse_saramin_detail_html, JobDetailParsed};
use crate::crawlers::spike_parser::{parse_saramin_html, RawJobItem};
use crate::crawlers::{
    execute_text_request, map_join_error, validate_non_empty_external_id,
};
use crate::helpers::location_helper::PlatformLocationCodes;
use crate::helpers::query_builder_helper::{
    build_saramin_search_url_with_base, build_saramin_search_url_with_filters,
    build_saramin_search_url_with_locations,
};
use crate::helpers::text_cleaner_helper::clean_text;
use crate::models::CareerFilter;
use crate::utils::error_util::AppError;
use crate::utils::trace_util;

/// 사람인 운영 기본 호스트 URL.
const SARAMIN_DEFAULT_BASE_URL: &str = "https://www.saramin.co.kr";

/// 사람인 1차 상세 페이지 본문이 비어 있는 것으로 간주하는 최소 문자 수 기준.
const SARAMIN_MIN_BODY_CHARS: usize = 50;

/// 사람인 플랫폼 크롤링(목록 GET, 상세 GET 및 `view-detail` 2차 폴백)을 수행하는 크롤러 구조체.
#[derive(Debug, Clone)]
#[allow(dead_code)] // Task 04 Milestone 2B(CrawlManager) 및 Task 05+에서 사용 예정
pub struct SaraminCrawler {
    /// HTTP 요청 전송에 사용하는 공유 비동기 클라이언트.
    client: reqwest::Client,
    /// 동시 요청 상한(5~8)을 제어하는 공유 세마포어.
    semaphore: Arc<Semaphore>,
    /// 사람인 기본 호스트 URL (테스트 시 로컬 목 서버 주소로 치환 가능).
    base_url: String,
}

#[allow(dead_code)] // Task 04 Milestone 2B(CrawlManager) 및 Task 05+에서 사용 예정
impl SaraminCrawler {
    /// 기본 사람인 운영 호스트(`https://www.saramin.co.kr`)를 대상으로 `SaraminCrawler`를 생성합니다.
    ///
    /// - 목적: 운영 환경에서 사람인 목록 및 상세 크롤링을 수행하는 기본 크롤러 인스턴스를 초기화합니다.
    /// - 입력/인자: `client` - 공유 `reqwest::Client`, `semaphore` - 동시 요청 제어 세마포어(`Arc<Semaphore>`)
    /// - 반환값: 초기화된 `SaraminCrawler`
    /// - 에러: 없음
    pub fn new(client: reqwest::Client, semaphore: Arc<Semaphore>) -> Self {
        Self::with_base_url(client, semaphore, SARAMIN_DEFAULT_BASE_URL)
    }

    /// 사용자 지정 기준 호스트 URL을 사용해 `SaraminCrawler`를 생성합니다.
    ///
    /// - 목적: 오프라인 테스트의 로컬 목 HTTP 서버 등 커스텀 기준 URL로 요청을 라우팅할 수 있도록 합니다.
    /// - 입력/인자: `client` - 공유 `reqwest::Client`, `semaphore` - 동시 요청 제어 세마포어, `base_url` - 후행 슬래시 유무와 무관한 기준 URL
    /// - 반환값: 지정된 `base_url`이 설정된 `SaraminCrawler`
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

    /// 키워드로 사람인 검색 결과 HTML을 수집하고 `spawn_blocking` 풀에서 파싱하여 `RawJobItem` 목록을 반환합니다.
    ///
    /// - 목적: 수도권·신입/초년차·정규직 고정 필터가 적용된 사람인 검색 페이지를 비동기 수집하고 CPU 바운드 DOM 파싱을 분리 실행합니다.
    /// - 입력/인자: `keyword` - 검색 키워드 문자열, `trace_id` - 분산 추적 식별자(공백 시 UUID 자동 발급)
    /// - 반환값: 추출된 사람인 `Vec<RawJobItem>`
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

    /// 키워드와 동적 지역 코드(`PlatformLocationCodes`)를 사용해 사람인 검색 목록을 수집합니다.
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

        let search_base = format!("{}/zf_user/search", self.base_url.trim_end_matches('/'));
        let url = if *locations == PlatformLocationCodes::default_seoul_gyeonggi() {
            build_saramin_search_url_with_base(&search_base, keyword)?
        } else {
            build_saramin_search_url_with_locations(&search_base, keyword, locations)?
        };

        let html = execute_text_request(
            self.client.get(&url),
            &self.semaphore,
            "사람인",
            &resolved_trace_id,
        )
        .await?;

        let spawn_trace_id = resolved_trace_id.clone();
        tokio::task::spawn_blocking(move || parse_saramin_html(&html, &spawn_trace_id))
            .await
            .map_err(|err| map_join_error(err, "사람인", &resolved_trace_id))?
    }

    /// 키워드, 동적 지역 코드(`PlatformLocationCodes`), 통합 경력 조건(`CareerFilter`)을 사용해 사람인 검색 목록을 수집합니다.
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

        let search_base = format!("{}/zf_user/search", self.base_url.trim_end_matches('/'));
        let url = build_saramin_search_url_with_filters(&search_base, keyword, locations, career)?;

        let html = execute_text_request(
            self.client.get(&url),
            &self.semaphore,
            "사람인",
            &resolved_trace_id,
        )
        .await?;

        let spawn_trace_id = resolved_trace_id.clone();
        tokio::task::spawn_blocking(move || parse_saramin_html(&html, &spawn_trace_id))
            .await
            .map_err(|err| map_join_error(err, "사람인", &resolved_trace_id))?
    }

    /// 공고 ID(`external_id`)로 사람인 상세 페이지를 수집하며, 본문 누락/iframe 감지 시 `view-detail` 2차 폴백을 수행합니다.
    ///
    /// - 목적: 사람인의 1차 릴레이 뷰(`/zf_user/jobs/relay/view`) 응답이 비동기 프레임이나 50자 미만의 빈 컨테이너만 반환하는 경우,
    ///   세마포어 퍼밋을 즉시 반납하고 DOM 분석(`spawn_blocking`) 후 새 퍼밋으로 `/zf_user/jobs/relay/view-detail` 2차 폴백 GET을 호출해 온전한 상세 본문을 확보합니다.
    /// - 입력/인자: `external_id` - 사람인 공고 식별자(`rec_idx`), `trace_id` - 분산 추적 식별자
    /// - 반환값: 1차 및 필요 시 2차 폴백 결과가 병합된 `JobDetailParsed`
    /// - 에러: 빈 `external_id`(`CRAWL_WARN_PARSE_FAILED`), 1차/2차 HTTP 타임아웃·네트워크·429 오류, 파싱 태스크 조인 오류
    #[tracing::instrument(skip(self), ret, err)]
    #[allow(clippy::result_large_err)]
    pub async fn fetch_detail(
        &self,
        external_id: &str,
        trace_id: &str,
    ) -> Result<JobDetailParsed, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        let trimmed_id = validate_non_empty_external_id(external_id, "사람인", &resolved_trace_id)?;
        let first_url = format!(
            "{}/zf_user/jobs/relay/view?rec_idx={trimmed_id}",
            self.base_url.trim_end_matches('/')
        );

        // 1차 세마포어 퍼밋은 응답 본문 수신 직후 execute_text_request 내부에서 즉시 해제됩니다.
        let first_html = execute_text_request(
            self.client.get(&first_url),
            &self.semaphore,
            "사람인",
            &resolved_trace_id,
        )
        .await?;

        let (first_parsed, needs_fallback, optional_iframe_src) =
            tokio::task::spawn_blocking(move || analyze_saramin_first_detail(&first_html))
                .await
                .map_err(|err| map_join_error(err, "사람인", &resolved_trace_id))?;

        if !needs_fallback {
            return Ok(first_parsed);
        }

        // 2차 폴백 이유: 1차 뷰가 통이미지/비동기 iframe이거나 본문 50자 미만이어서 view-detail에서 실제 채용 요강을 재수집합니다.
        let fallback_url = resolve_saramin_fallback_url(
            &self.base_url,
            trimmed_id,
            optional_iframe_src.as_deref(),
        );

        tracing::debug!(
            trace_id = %resolved_trace_id,
            external_id = %trimmed_id,
            fallback_url = %fallback_url,
            "사람인 상세 1차 응답 본문 부족/iframe 감지로 view-detail 2차 폴백 GET을 수행합니다."
        );

        let second_html = execute_text_request(
            self.client.get(&fallback_url),
            &self.semaphore,
            "사람인",
            &resolved_trace_id,
        )
        .await?;

        let second_parsed =
            tokio::task::spawn_blocking(move || parse_saramin_detail_html(&second_html))
                .await
                .map_err(|err| map_join_error(err, "사람인", &resolved_trace_id))?;

        Ok(merge_saramin_details(first_parsed, second_parsed))
    }
}

/// 사람인 1차 상세 HTML을 파싱하고 `view-detail` 2차 폴백 필요 여부 및 `iframe` 경로를 판정합니다.
///
/// - 목적: `spawn_blocking` 워커 스레드 내부에서 1차 상세 파싱과 본문 길이(`50자` 미만)·콘텐츠 `iframe` 존재 여부 검사를 한 번에 수행합니다.
/// - 입력/인자: `first_html` - 1차 `/zf_user/jobs/relay/view` 응답 HTML 문자열
/// - 반환값: `(1차 JobDetailParsed, 2차 폴백 필요 여부, view-detail iframe src 옵션)` 튜플
/// - 에러: 없음
fn analyze_saramin_first_detail(first_html: &str) -> (JobDetailParsed, bool, Option<String>) {
    let first_parsed = parse_saramin_detail_html(first_html);
    let document = Html::parse_document(first_html);

    let body_char_count = extract_saramin_body_char_count(&document);
    let (has_content_iframe, optional_iframe_src) = inspect_saramin_content_iframe(&document);

    let needs_fallback =
        first_parsed.is_fallback || body_char_count < SARAMIN_MIN_BODY_CHARS || has_content_iframe;

    (first_parsed, needs_fallback, optional_iframe_src)
}

/// 사람인 상세 본문 후보 컨테이너(`div.user_content`, `div.wrap_jv_cont`, `div.jv_detail`)의 정제 문자 수를 계산합니다.
///
/// - 목적: 스파이크 상세 파서와 동일한 우선순위 셀렉터로 실제 본문 텍스트 분량이 50자 이상인지 판별합니다.
/// - 입력/인자: `document` - 파싱된 `scraper::Html` 문서 참조
/// - 반환값: 정제된 본문 텍스트의 유니코드 문자 개수(`usize`)
/// - 에러: 없음
fn extract_saramin_body_char_count(document: &Html) -> usize {
    for css in ["div.user_content", "div.wrap_jv_cont", "div.jv_detail"] {
        let Ok(sel) = Selector::parse(css) else {
            continue;
        };
        let mut combined = String::new();
        for el in document.select(&sel) {
            let text = clean_text(&el.text().collect::<String>());
            if !text.is_empty() {
                if !combined.is_empty() {
                    combined.push(' ');
                }
                combined.push_str(&text);
            }
        }
        if !combined.is_empty() {
            return combined.chars().count();
        }
    }
    0
}

/// 사람인 1차 HTML 내 유틸리티/추적용이 아닌 본문 콘텐츠 `iframe` 존재 여부와 `view-detail` 소스를 탐지합니다.
///
/// - 목적: `downloadFrame`, `quick_apply_frame`, `quick_apply_layer_frame`, Google Tag Manager, `about:blank` 등 보조 프레임을 제외하고
///   실제 채용 본문 iframe(`view-detail`, `relay`, `iframe_content_0` 등)이 있는 경우 2차 폴백 대상으로 식별합니다.
/// - 입력/인자: `document` - 파싱된 `scraper::Html` 문서 참조
/// - 반환값: `(콘텐츠 iframe 존재 여부, view-detail src 옵션)` 튜플
/// - 에러: 없음
fn inspect_saramin_content_iframe(document: &Html) -> (bool, Option<String>) {
    let Ok(iframe_sel) = Selector::parse("iframe") else {
        return (false, None);
    };

    // 본문 컨테이너 내부 iframe은 명시적 콘텐츠 프레임으로 간주하기 위해 별도 확인합니다.
    let content_iframe_selectors = [
        "div.user_content iframe",
        "div.wrap_jv_cont iframe",
        "div.jv_detail iframe",
    ];
    let mut has_container_iframe = false;
    for css in content_iframe_selectors {
        if let Ok(sel) = Selector::parse(css) {
            for frame in document.select(&sel) {
                let id = frame.value().attr("id").unwrap_or_default();
                let src = frame.value().attr("src").unwrap_or_default();
                if !is_utility_or_tracking_iframe(id, src, true) {
                    has_container_iframe = true;
                    break;
                }
            }
        }
        if has_container_iframe {
            break;
        }
    }

    let mut has_content_iframe = has_container_iframe;
    let mut view_detail_src: Option<String> = None;

    for frame in document.select(&iframe_sel) {
        let id = frame.value().attr("id").unwrap_or_default();
        let name = frame.value().attr("name").unwrap_or_default();
        let src = frame.value().attr("src").unwrap_or_default().trim();

        let id_or_name = if !id.is_empty() { id } else { name };
        let is_explicit_content_id = id.eq_ignore_ascii_case("iframe_content_0");
        let src_lower = src.to_ascii_lowercase();
        let is_explicit_content_src =
            src_lower.contains("view-detail") || src_lower.contains("/zf_user/jobs/relay");

        if is_explicit_content_src && view_detail_src.is_none() && is_usable_view_detail_src(src) {
            view_detail_src = Some(src.to_string());
        }

        if is_explicit_content_id || is_explicit_content_src {
            has_content_iframe = true;
            continue;
        }

        if !is_utility_or_tracking_iframe(id_or_name, src, false) {
            has_content_iframe = true;
        }
    }

    (has_content_iframe, view_detail_src)
}

/// 사람인 페이지의 유틸리티/추적 전용 `iframe`인지 판별합니다.
///
/// - 목적: 파일 다운로드, 간편 입사지원 레이어, GTM 추적 등 본문과 무관한 `iframe`이 불필요한 2차 폴백을 유발하지 않도록 걸러냅니다.
/// - 입력/인자: `id_or_name` - `iframe`의 `id` 또는 `name` 속성, `src` - `src` 속성, `inside_content_container` - 본문 컨테이너 내부 여부
/// - 반환값: 유틸리티/추적용 프레임이면 `true`, 본문 후보 프레임이면 `false`
/// - 에러: 없음
fn is_utility_or_tracking_iframe(
    id_or_name: &str,
    src: &str,
    inside_content_container: bool,
) -> bool {
    let id_lower = id_or_name.trim().to_ascii_lowercase();
    let src_lower = src.trim().to_ascii_lowercase();

    if matches!(
        id_lower.as_str(),
        "downloadframe" | "quick_apply_frame" | "quick_apply_layer_frame"
    ) {
        return true;
    }

    if src_lower.contains("googletagmanager.com") {
        return true;
    }

    // 본문 컨테이너 밖의 단순 빈 프레임(about:blank 또는 src 누락)은 보조 UI 프레임으로 취급합니다.
    if !inside_content_container && (src_lower.is_empty() || src_lower == "about:blank") {
        return true;
    }

    false
}

/// `iframe`의 `src` 속성이 `view-detail` 폴백 경로 추출에 안전하게 사용할 수 있는 형식인지 검사합니다.
///
/// - 목적: `about:blank`, `javascript:`, `data:` 등 비HTTP(S) 스킴을 배제하고 유효한 `view-detail` 경로만 허용합니다.
/// - 입력/인자: `src` - 검사할 `iframe`의 `src` 문자열
/// - 반환값: 경로 추출 대상으로 사용 가능하면 `true`
/// - 에러: 없음
fn is_usable_view_detail_src(src: &str) -> bool {
    let trimmed = src.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower == "about:blank" || lower.starts_with("javascript:") || lower.starts_with("data:") {
        return false;
    }
    lower.contains("view-detail")
}

/// 1차 HTML에서 추출된 `iframe` 경로 또는 기본 규칙을 현재 `base_url`에 안전하게 결합해 2차 폴백 URL을 생성합니다.
///
/// - 목적: 운영 HTML에 `https://www.saramin.co.kr/...` 절대 URL이 있더라도 오프라인 테스트 시 목 서버(`self.base_url`)를 우회하지 않도록
///   오직 `path`와 `query`만 추출하여 `base_url`에 재결합합니다.
/// - 입력/인자: `base_url` - 현재 크롤러의 기준 호스트 URL, `external_id` - 공고 식별자, `optional_iframe_src` - 탐지된 `view-detail` `iframe` `src`
/// - 반환값: `base_url` 기준의 2차 폴백 GET URL(`String`)
/// - 에러: 없음
fn resolve_saramin_fallback_url(
    base_url: &str,
    external_id: &str,
    optional_iframe_src: Option<&str>,
) -> String {
    let normalized_base = base_url.trim().trim_end_matches('/');

    if let Some(raw_src) = optional_iframe_src {
        let trimmed_src = raw_src.trim();
        if is_usable_view_detail_src(trimmed_src) {
            if let Ok(parsed) = reqwest::Url::parse(trimmed_src) {
                if parsed.scheme() == "http" || parsed.scheme() == "https" {
                    let path = parsed.path();
                    return match parsed.query() {
                        Some(query) if !query.is_empty() => {
                            format!("{normalized_base}{path}?{query}")
                        }
                        _ => format!("{normalized_base}{path}"),
                    };
                }
            } else if trimmed_src.starts_with("//") {
                if let Ok(parsed) = reqwest::Url::parse(&format!("https:{trimmed_src}")) {
                    let path = parsed.path();
                    return match parsed.query() {
                        Some(query) if !query.is_empty() => {
                            format!("{normalized_base}{path}?{query}")
                        }
                        _ => format!("{normalized_base}{path}"),
                    };
                }
            } else if trimmed_src.starts_with('/') {
                return format!("{normalized_base}{trimmed_src}");
            }
        }
    }

    format!("{normalized_base}/zf_user/jobs/relay/view-detail?rec_idx={external_id}")
}

/// 사람인 1차 `view` 메타데이터와 2차 `view-detail` 본문 파싱 결과를 병합합니다.
///
/// - 목적: 외곽 `view` 페이지의 지원 버튼·메타 정보는 유지하면서, 2차 `view-detail`에서 확보한 기술 스택·재택 형태·섹션 요약을 우선 반영합니다.
/// - 입력/인자: `first` - 1차 파싱 결과, `second` - 2차 `view-detail` 파싱 결과
/// - 반환값: 중복 제거 및 우선순위가 반영된 최종 `JobDetailParsed`
/// - 에러: 없음
fn merge_saramin_details(first: JobDetailParsed, second: JobDetailParsed) -> JobDetailParsed {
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

    let second_has_content = !second.is_fallback
        || !second.tech_tags.is_empty()
        || second.main_tasks.is_some()
        || second.qualifications.is_some()
        || second.preferred_skills.is_some();

    let is_remote = if second.is_remote != 0 {
        second.is_remote
    } else {
        first.is_remote
    };
    let main_tasks = second.main_tasks.or(first.main_tasks);
    let qualifications = second.qualifications.or(first.qualifications);
    let preferred_skills = second.preferred_skills.or(first.preferred_skills);
    let is_external_apply = first.is_external_apply || second.is_external_apply;
    let is_fallback = if second_has_content {
        second.is_fallback
    } else {
        first.is_fallback && second.is_fallback
    };

    JobDetailParsed {
        is_remote,
        tech_tags: merged_tags,
        main_tasks,
        qualifications,
        preferred_skills,
        is_external_apply,
        is_fallback,
        applicants_count: second.applicants_count.or(first.applicants_count),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;
    use std::time::Duration;

    use axum::extract::{Query, State};
    use axum::http::{HeaderMap, StatusCode};
    use axum::response::Html as AxumHtml;
    use axum::routing::get;
    use axum::Router;

    /// 사람인 목 HTTP 서버를 `127.0.0.1:0`에 바인딩하고 `(base_url, JoinHandle)`을 반환합니다.
    async fn spawn_mock_server(app: Router) -> (String, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("사람인 목 서버 바인딩 실패");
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

    /// 사람인 `fetch_list`가 고정 쿼리 파라미터와 `x-trace-id` 헤더를 전송하고 `fixtures/saramin_sample.html`을 파싱하는지 검증합니다.
    #[tokio::test]
    async fn test_saramin_fetch_list_parses_fixture_and_propagates_trace_header() {
        #[derive(Default)]
        struct ListState {
            captured_trace: Mutex<Option<String>>,
            captured_query: Mutex<HashMap<String, String>>,
        }

        let state = Arc::new(ListState::default());
        let app = Router::new()
            .route(
                "/zf_user/search",
                get(
                    |State(st): State<Arc<ListState>>,
                     headers: HeaderMap,
                     Query(params): Query<HashMap<String, String>>| async move {
                        *st.captured_trace.lock().expect("trace 잠금 실패") = headers
                            .get(trace_util::TRACE_ID_HEADER)
                            .and_then(|v| v.to_str().ok())
                            .map(str::to_string);
                        *st.captured_query.lock().expect("query 잠금 실패") = params;
                        AxumHtml(include_str!("../../../fixtures/saramin_sample.html"))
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
        let crawler = SaraminCrawler::with_base_url(client, Arc::new(Semaphore::new(5)), &base_url);

        let items = crawler
            .fetch_list("Rust 백엔드", "trace-saramin-list-01")
            .await
            .expect("사람인 목록 수집은 성공해야 합니다");

        assert!(items.len() >= 10, "최소 10건 이상 수집되어야 합니다");
        assert!(items.iter().all(|item| item.platform == "SARAMIN"));

        assert_eq!(
            state
                .captured_trace
                .lock()
                .expect("trace 잠금 실패")
                .as_deref(),
            Some("trace-saramin-list-01")
        );
        let query = state.captured_query.lock().expect("query 잠금 실패");
        assert_eq!(
            query.get("searchword").map(String::as_str),
            Some("Rust 백엔드")
        );
        assert_eq!(
            query.get("loc_mcd").map(String::as_str),
            Some("101000,102000")
        );
        assert_eq!(query.get("exp_cd").map(String::as_str), Some("1,2"));
        assert_eq!(query.get("exp_max").map(String::as_str), Some("1"));
        assert_eq!(query.get("job_type").map(String::as_str), Some("1"));

        handle.abort();
    }

    /// 사람인 `view-detail` 2차 폴백 Case A: `fixtures/detail_saramin_sample.html`(< 50자) 시 2차 폴백을 호출하고 태그/풀재택을 추출하는지 검증합니다.
    #[tokio::test]
    async fn test_saramin_fetch_detail_case_a_fixture_triggers_view_detail_fallback() {
        #[derive(Default)]
        struct FallbackState {
            view_hits: AtomicUsize,
            view_detail_hits: AtomicUsize,
            view_detail_rec_idx: Mutex<Option<String>>,
            view_detail_trace: Mutex<Option<String>>,
        }

        let state = Arc::new(FallbackState::default());
        let app = Router::new()
            .route(
                "/zf_user/jobs/relay/view",
                get(|State(st): State<Arc<FallbackState>>| async move {
                    st.view_hits.fetch_add(1, Ordering::SeqCst);
                    AxumHtml(include_str!("../../../fixtures/detail_saramin_sample.html"))
                }),
            )
            .route(
                "/zf_user/jobs/relay/view-detail",
                get(
                    |State(st): State<Arc<FallbackState>>,
                     headers: HeaderMap,
                     Query(params): Query<HashMap<String, String>>| async move {
                        st.view_detail_hits.fetch_add(1, Ordering::SeqCst);
                        *st.view_detail_rec_idx.lock().expect("rec_idx 잠금 실패") =
                            params.get("rec_idx").cloned();
                        *st.view_detail_trace.lock().expect("trace 잠금 실패") = headers
                            .get(trace_util::TRACE_ID_HEADER)
                            .and_then(|v| v.to_str().ok())
                            .map(str::to_string);
                        AxumHtml(
                            r#"<html><body><div class="user_content">
                            [담당업무]
                            - Rust 기반 고성능 크롤러 및 API 서버 개발
                            - PostgreSQL 데이터베이스 설계 및 튜닝
                            [근무조건]
                            - 100% 원격근무 및 풀재택 가능 환경입니다.
                            </div></body></html>"#,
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
        let crawler = SaraminCrawler::with_base_url(client, Arc::new(Semaphore::new(5)), &base_url);

        let detail = crawler
            .fetch_detail("55706180", "trace-saramin-case-a")
            .await
            .expect("사람인 2차 폴백 상세 수집 성공");

        assert_eq!(state.view_hits.load(Ordering::SeqCst), 1);
        assert_eq!(state.view_detail_hits.load(Ordering::SeqCst), 1);
        assert_eq!(
            state
                .view_detail_rec_idx
                .lock()
                .expect("rec_idx 잠금 실패")
                .as_deref(),
            Some("55706180")
        );
        assert_eq!(
            state
                .view_detail_trace
                .lock()
                .expect("trace 잠금 실패")
                .as_deref(),
            Some("trace-saramin-case-a")
        );
        assert!(detail.tech_tags.contains(&"Rust".to_string()));
        assert!(detail.tech_tags.contains(&"PostgreSQL".to_string()));
        assert_eq!(detail.is_remote, 2);
        assert!(!detail.is_fallback);

        handle.abort();
    }

    /// 사람인 `view-detail` 2차 폴백 Case B: 절대 URL `iframe[src="https://www.saramin.co.kr/..."]`이 목 서버 `base_url`로 재작성되어 호출되는지 검증합니다.
    #[tokio::test]
    async fn test_saramin_fetch_detail_case_b_absolute_iframe_routes_to_mock_base_url() {
        #[derive(Default)]
        struct IframeState {
            view_hits: AtomicUsize,
            view_detail_hits: AtomicUsize,
            captured_rec_idx: Mutex<Option<String>>,
        }

        let state = Arc::new(IframeState::default());
        let app = Router::new()
            .route(
                "/zf_user/jobs/relay/view",
                get(|State(st): State<Arc<IframeState>>| async move {
                    st.view_hits.fetch_add(1, Ordering::SeqCst);
                    AxumHtml(
                        r#"<html><body><div class="user_content">
                        <p>본문 안내가 50자를 충분히 넘기더라도 내부에 view-detail iframe이 존재하면 반드시 폴백이 동작해야 합니다.</p>
                        <iframe src="https://www.saramin.co.kr/zf_user/jobs/relay/view-detail?rec_idx=777"></iframe>
                        </div></body></html>"#,
                    )
                }),
            )
            .route(
                "/zf_user/jobs/relay/view-detail",
                get(
                    |State(st): State<Arc<IframeState>>,
                     Query(params): Query<HashMap<String, String>>| async move {
                        st.view_detail_hits.fetch_add(1, Ordering::SeqCst);
                        *st.captured_rec_idx.lock().expect("rec_idx 잠금 실패") =
                            params.get("rec_idx").cloned();
                        AxumHtml(
                            r#"<html><body><div class="user_content">
                            - Rust 및 Docker 기반 분산 수집 시스템을 구축하며 풀재택 근무를 지원합니다. 충분한 상세 본문입니다.
                            </div></body></html>"#,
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
        let crawler = SaraminCrawler::with_base_url(client, Arc::new(Semaphore::new(5)), &base_url);

        let detail = crawler
            .fetch_detail("555", "trace-saramin-case-b")
            .await
            .expect("iframe 경로 재작성 후 2차 폴백 수집 성공");

        assert_eq!(state.view_hits.load(Ordering::SeqCst), 1);
        assert_eq!(state.view_detail_hits.load(Ordering::SeqCst), 1);
        assert_eq!(
            state
                .captured_rec_idx
                .lock()
                .expect("rec_idx 잠금 실패")
                .as_deref(),
            Some("777")
        );
        assert!(detail.tech_tags.contains(&"Rust".to_string()));
        assert!(detail.tech_tags.contains(&"Docker".to_string()));
        assert_eq!(detail.is_remote, 2);

        handle.abort();
    }

    /// 사람인 `view-detail` 2차 폴백 Case C: `div.user_content` 본문이 50자 이상이고 콘텐츠 iframe이 없으면 2차 폴백을 호출하지 않음을 검증합니다.
    #[tokio::test]
    async fn test_saramin_fetch_detail_case_c_sufficient_body_skips_fallback() {
        #[derive(Default)]
        struct NonFallbackState {
            view_hits: AtomicUsize,
            view_detail_hits: AtomicUsize,
        }

        let state = Arc::new(NonFallbackState::default());
        let app = Router::new()
            .route(
                "/zf_user/jobs/relay/view",
                get(|State(st): State<Arc<NonFallbackState>>| async move {
                    st.view_hits.fetch_add(1, Ordering::SeqCst);
                    AxumHtml(
                        r#"<html><body>
                        <div class="user_content">
                            [담당업무]
                            - TypeScript 및 React 기반 웹 프론트엔드 서비스를 설계하고 개발합니다.
                            - 주 2일 재택근무 하이브리드 근무 제도를 운영 중입니다.
                        </div>
                        <iframe id="downloadFrame" src="about:blank"></iframe>
                        <iframe src="https://www.googletagmanager.com/ns.html?id=GTM-TEST"></iframe>
                        </body></html>"#,
                    )
                }),
            )
            .route(
                "/zf_user/jobs/relay/view-detail",
                get(|State(st): State<Arc<NonFallbackState>>| async move {
                    st.view_detail_hits.fetch_add(1, Ordering::SeqCst);
                    AxumHtml("<html><body></body></html>")
                }),
            )
            .with_state(Arc::clone(&state));

        let (base_url, handle) = spawn_mock_server(app).await;
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .expect("HTTP 클라이언트 생성 실패");
        let crawler = SaraminCrawler::with_base_url(client, Arc::new(Semaphore::new(5)), &base_url);

        let detail = crawler
            .fetch_detail("666", "trace-saramin-case-c")
            .await
            .expect("충분한 본문은 1차 응답으로 완료되어야 합니다");

        assert_eq!(state.view_hits.load(Ordering::SeqCst), 1);
        assert_eq!(state.view_detail_hits.load(Ordering::SeqCst), 0);
        assert!(detail.tech_tags.contains(&"TypeScript".to_string()));
        assert!(detail.tech_tags.contains(&"React".to_string()));
        assert_eq!(detail.is_remote, 1);
        assert!(!detail.is_fallback);

        handle.abort();
    }

    /// 사람인 `view-detail` 2차 폴백 Case D: 1차 외곽 페이지의 태그·재택·외부지원 메타데이터가 2차 본문 결과와 손실 없이 병합되는지 검증합니다.
    #[tokio::test]
    async fn test_saramin_fetch_detail_case_d_merges_first_and_second_fields() {
        let app = Router::new()
            .route(
                "/zf_user/jobs/relay/view",
                get(|| async move {
                    AxumHtml(
                        r#"<html>
                        <head>
                            <meta name="description" content="Python 및 FastAPI 기반 백엔드 플랫폼 엔지니어를 모집합니다. 주 2일 재택근무 하이브리드 운영 중입니다." />
                        </head>
                        <body>
                            <a class="btn_apply">홈페이지 지원</a>
                            <div class="user_content">짧은 안내</div>
                        </body></html>"#,
                    )
                }),
            )
            .route(
                "/zf_user/jobs/relay/view-detail",
                get(|| async move {
                    AxumHtml(
                        r#"<html><body><div class="user_content">
                        [담당업무]
                        - Rust 및 PostgreSQL 기반 비동기 백엔드 API 서버를 개발합니다.
                        [자격요건]
                        - FastAPI 또는 Rust 실무/프로젝트 경험 보유자
                        [우대사항]
                        - Docker 컨테이너 운영 경험 우대
                        </div></body></html>"#,
                    )
                }),
            );

        let (base_url, handle) = spawn_mock_server(app).await;
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .expect("HTTP 클라이언트 생성 실패");
        let crawler = SaraminCrawler::with_base_url(client, Arc::new(Semaphore::new(5)), &base_url);

        let detail = crawler
            .fetch_detail("888", "trace-saramin-case-d")
            .await
            .expect("1차/2차 병합 상세 조회 성공");

        // 1차 메타의 Python, FastAPI와 2차 본문의 Rust, PostgreSQL, Docker가 중복 없이 모두 유지되어야 합니다.
        assert_eq!(
            detail.tech_tags,
            vec!["Python", "FastAPI", "Rust", "Docker", "PostgreSQL"]
        );
        // 2차 본문에 재택 키워드가 없으므로 1차 메타의 하이브리드(1)가 보존되어야 합니다.
        assert_eq!(detail.is_remote, 1);
        assert!(detail.is_external_apply);
        assert!(detail
            .main_tasks
            .as_deref()
            .is_some_and(|s| s.contains("Rust 및 PostgreSQL")));
        assert!(detail
            .qualifications
            .as_deref()
            .is_some_and(|s| s.contains("FastAPI")));
        assert!(detail
            .preferred_skills
            .as_deref()
            .is_some_and(|s| s.contains("Docker")));
        assert!(!detail.is_fallback);

        handle.abort();
    }

    /// 사람인 크롤러의 네트워크 단절(`CRAWL_ERROR_NETWORK`), HTTP 429(`CRAWL_WARN_THROTTLED`), 타임아웃(`CRAWL_WARN_TIMEOUT`), 빈 ID(`CRAWL_WARN_PARSE_FAILED`) 에러 코드를 검증합니다.
    #[tokio::test]
    async fn test_saramin_error_codes_network_throttled_timeout_and_empty_id() {
        // 1) 빈 external_id -> CRAWL_WARN_PARSE_FAILED
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(10))
            .build()
            .expect("HTTP 클라이언트 생성 실패");
        let closed_crawler = SaraminCrawler::with_base_url(
            client.clone(),
            Arc::new(Semaphore::new(5)),
            closed_local_base_url(),
        );
        let empty_err = closed_crawler
            .fetch_detail("   ", "trace-saramin-empty")
            .await
            .expect_err("빈 external_id는 실패해야 합니다");
        assert_eq!(empty_err.to_response().code, "CRAWL_WARN_PARSE_FAILED");
        assert_eq!(empty_err.to_response().trace_id, "trace-saramin-empty");

        // 2) 닫힌 TCP 포트 -> CRAWL_ERROR_NETWORK
        let net_err = closed_crawler
            .fetch_list("Rust", "trace-saramin-net")
            .await
            .expect_err("닫힌 포트는 네트워크 에러를 반환해야 합니다");
        assert_eq!(net_err.to_response().code, "CRAWL_ERROR_NETWORK");
        assert_eq!(net_err.to_response().trace_id, "trace-saramin-net");

        // 3) HTTP 429 -> CRAWL_WARN_THROTTLED, 지연 응답 -> CRAWL_WARN_TIMEOUT
        let app = Router::new()
            .route(
                "/zf_user/search",
                get(|| async move { (StatusCode::TOO_MANY_REQUESTS, "Too Many Requests") }),
            )
            .route(
                "/zf_user/jobs/relay/view",
                get(|| async move {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    AxumHtml("<html><body>delayed</body></html>")
                }),
            );
        let (base_url, handle) = spawn_mock_server(app).await;

        let throttled_err =
            SaraminCrawler::with_base_url(client, Arc::new(Semaphore::new(5)), &base_url)
                .fetch_list("Rust", "trace-saramin-429")
                .await
                .expect_err("HTTP 429는 CRAWL_WARN_THROTTLED를 반환해야 합니다");
        assert_eq!(throttled_err.to_response().code, "CRAWL_WARN_THROTTLED");

        let fast_timeout_client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_millis(80))
            .build()
            .expect("타임아웃 테스트용 클라이언트 생성 실패");
        let timeout_err = SaraminCrawler::with_base_url(
            fast_timeout_client,
            Arc::new(Semaphore::new(5)),
            &base_url,
        )
        .fetch_detail("12345", "trace-saramin-timeout")
        .await
        .expect_err("지연 응답은 CRAWL_WARN_TIMEOUT을 반환해야 합니다");
        assert_eq!(timeout_err.to_response().code, "CRAWL_WARN_TIMEOUT");

        handle.abort();
    }
}
