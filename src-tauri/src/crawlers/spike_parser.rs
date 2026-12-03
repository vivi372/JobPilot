//! 3사(사람인, 잡코리아, 인크루트) 실측 HTML 덤프 기반 스파이크 파서 및 규칙 검증 모듈.

use std::sync::OnceLock;

use regex::Regex;
use scraper::{ElementRef, Html, Selector};

use crate::helpers::text_cleaner_helper::{
    clean_text, extract_applicants_count, normalize_deadline, normalize_optional_text,
};
use crate::utils::error_util::{AppDomain, AppError, AppErrorResponse, UxTag};
use crate::utils::trace_util;

/// 3사 채용 공고 HTML에서 공통으로 추출하는 원시 공고 데이터 전송 객체(DTO).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RawJobItem {
    /// 채용 플랫폼 식별자 (`"SARAMIN"`, `"JOBKOREA"`, `"INCRUIT"`).
    pub platform: String,
    /// 플랫폼 고유 공고 ID 문자열.
    pub external_id: String,
    /// 정제된 기업명.
    pub company_name: String,
    /// 정제된 공고 제목.
    pub title: String,
    /// 공고 원문 상세 URL.
    pub detail_url: String,
    /// 마감일 문자열 (상시/채용시/누락 시 `None`).
    pub deadline: Option<String>,
    /// 실시간 지원자 수 (추출 불가 시 `0`).
    pub applicants_count: i32,
    /// 근무 지역 텍스트 (추출 불가 시 `None`).
    pub location: Option<String>,
}

/// 인크루트 상세 링크에서 `job=` 쿼리 파라미터 숫자를 추출하기 위한 정규식 캐시.
static INCRUIT_JOB_PARAM_REGEX: OnceLock<Regex> = OnceLock::new();
/// 사람인 요소 `id` 속성 등에서 연속 숫자를 추출하기 위한 정규식 캐시.
static DIGITS_REGEX: OnceLock<Regex> = OnceLock::new();

/// CSS 셀렉터를 컴파일하고 실패 시 규격화된 `CRAWL_WARN_PARSE_FAILED` 에러로 변환합니다.
///
/// - 목적: 정적 CSS 셀렉터 문자열 파싱 실패 시 패닉 없이 추적 가능한 `AppError`를 반환합니다.
/// - 입력/인자: `css` - CSS 셀렉터 문자열, `trace_id` - 정규화된 추적 식별자
/// - 반환값: 컴파일된 `scraper::Selector`
/// - 에러: CSS 문법 오류 시 `CRAWL_WARN_PARSE_FAILED`
#[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
fn compile_selector(css: &str, trace_id: &str) -> Result<Selector, AppError> {
    Selector::parse(css).map_err(|err| {
        AppError::Structured(AppErrorResponse::new(
            AppDomain::Crawl,
            UxTag::Warn,
            "PARSE_FAILED",
            format!("CSS 셀렉터 파싱에 실패했습니다({css}): {err:?}"),
            trace_id,
        ))
    })
}

/// HTML 입력이 비어 있거나 공백뿐인 경우 `CRAWL_WARN_PARSE_FAILED` 에러를 반환합니다.
///
/// - 목적: 빈 응답이나 공백 응답이 파서에 유입될 때 즉시 경고 에러로 방어합니다.
/// - 입력/인자: `html` - 원본 HTML 문자열, `platform_label` - 플랫폼 한글명, `trace_id` - 정규화된 추적 식별자
/// - 반환값: 유효한 비공백 입력이면 `Ok(())`
/// - 에러: 빈 문자열 또는 공백만 존재 시 `CRAWL_WARN_PARSE_FAILED`
#[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
fn ensure_non_empty_html(html: &str, platform_label: &str, trace_id: &str) -> Result<(), AppError> {
    if html.trim().is_empty() {
        return Err(AppError::Structured(AppErrorResponse::new(
            AppDomain::Crawl,
            UxTag::Warn,
            "PARSE_FAILED",
            format!("{platform_label} HTML 응답이 비어 있습니다."),
            trace_id,
        )));
    }
    Ok(())
}

/// 요소 내부 텍스트를 모두 모아 공백 정제 후 반환합니다.
///
/// - 목적: `scraper::ElementRef`의 하위 텍스트 노드를 결합해 깨끗한 단일 문자열을 얻습니다.
/// - 입력/인자: `element` - 대상 HTML 요소 참조
/// - 반환값: 공백·개행이 정제된 텍스트 `String`
/// - 에러: 없음
fn element_clean_text(element: ElementRef<'_>) -> String {
    let raw: String = element.text().collect();
    clean_text(&raw)
}

/// 사람인 검색 결과 HTML을 파싱하여 `RawJobItem` 목록으로 반환합니다.
///
/// - 목적: `div.item_recruit` 컨테이너에서 공고 ID, 제목, 상세 URL, 기업명, 근무지, 마감일을 추출합니다.
/// - 입력/인자: `html` - 사람인 검색 결과 HTML 문자열, `trace_id` - 분산 추적 식별자
/// - 반환값: 추출된 `Vec<RawJobItem>` (정상 HTML이나 매칭 공고가 없으면 빈 벡터)
/// - 에러: 빈 HTML 입력 또는 셀렉터 오류 시 `CRAWL_WARN_PARSE_FAILED`
#[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
pub fn parse_saramin_html(html: &str, trace_id: &str) -> Result<Vec<RawJobItem>, AppError> {
    let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
    ensure_non_empty_html(html, "사람인", &resolved_trace_id)?;

    let document = Html::parse_document(html);
    let item_sel = compile_selector("div.item_recruit", &resolved_trace_id)?;
    let title_sel = compile_selector("h2.job_tit a", &resolved_trace_id)?;
    let corp_sel = compile_selector("strong.corp_name a", &resolved_trace_id)?;
    let corp_fallback_sel = compile_selector("strong.corp_name", &resolved_trace_id)?;
    let loc_sel = compile_selector("div.job_condition span:first-child", &resolved_trace_id)?;
    let date_sel = compile_selector("div.job_date span.date", &resolved_trace_id)?;
    let digits_re = DIGITS_REGEX
        .get_or_init(|| Regex::new(r"(\d+)").expect("숫자 추출 정규식 컴파일에 실패했습니다"));

    let mut items = Vec::new();
    for item in document.select(&item_sel) {
        let external_id = item
            .value()
            .attr("value")
            .map(clean_text)
            .filter(|v| !v.is_empty())
            .or_else(|| {
                item.value()
                    .attr("id")
                    .and_then(|id_attr| digits_re.captures(id_attr))
                    .and_then(|caps| caps.get(1))
                    .map(|m| m.as_str().to_string())
            })
            .unwrap_or_default();

        let title_link = item.select(&title_sel).next();
        let title = title_link.map(element_clean_text).unwrap_or_default();
        let raw_href = title_link
            .and_then(|a| a.value().attr("href"))
            .map(str::trim)
            .unwrap_or_default();
        let detail_url = if raw_href.starts_with('/') {
            format!("https://www.saramin.co.kr{raw_href}")
        } else {
            raw_href.to_string()
        };

        let company_name = item
            .select(&corp_sel)
            .next()
            .or_else(|| item.select(&corp_fallback_sel).next())
            .map(element_clean_text)
            .unwrap_or_default();

        if external_id.is_empty() || title.is_empty() || company_name.is_empty() {
            continue;
        }

        let location = normalize_optional_text(
            item.select(&loc_sel)
                .next()
                .map(element_clean_text)
                .as_deref(),
        );
        let deadline = normalize_deadline(
            item.select(&date_sel)
                .next()
                .map(element_clean_text)
                .as_deref(),
        );

        items.push(RawJobItem {
            platform: "SARAMIN".to_string(),
            external_id,
            company_name,
            title,
            detail_url,
            deadline,
            applicants_count: 0,
            location,
        });
    }

    Ok(items)
}

/// 잡코리아 `p.etc span.cell` 텍스트가 근무지인지 판별하기 위해 경력/학력/고용형태 토큰을 걸러냅니다.
///
/// - 목적: 학력이나 경력 셀이 생략된 공고에서 `"정규직"` 등의 고용형태가 `location`으로 오인 추출되는 현상을 방지합니다.
/// - 입력/인자: `cell_text` - 정제된 `span.cell` 텍스트
/// - 반환값: 근무지로 볼 수 있으면 `true`, 경력/학력/고용형태/기타 메타 토큰이면 `false`
/// - 에러: 없음
fn is_likely_location_cell(cell_text: &str) -> bool {
    if cell_text.is_empty() {
        return false;
    }
    let non_location_keywords = [
        "정규직",
        "계약직",
        "인턴",
        "파견직",
        "아르바이트",
        "프리랜서",
        "위촉직",
        "연수생",
        "병역특례",
        "신입",
        "경력",
        "학력무관",
        "고졸",
        "초대졸",
        "대졸",
        "석사",
        "박사",
        "주5일",
        "주6일",
        "면접후결정",
        "회사내규",
    ];
    !non_location_keywords
        .iter()
        .any(|kw| cell_text.contains(kw))
}

/// 인크루트 원시 응답 바이트(`EUC-KR` 또는 `UTF-8`)를 UTF-8 문자열로 디코딩합니다.
///
/// - 목적: 인크루트가 반환하는 `EUC-KR(CP949)` 바이트 스트림의 한글 깨짐 없이 UTF-8 문자열로 변환합니다.
/// - 입력/인자: `bytes` - HTTP 응답 또는 로컬 픽스처 원시 바이트 슬라이스
/// - 반환값: 디코딩된 UTF-8 `String`
/// - 에러: 없음
pub fn decode_incruit_bytes(bytes: &[u8]) -> String {
    if let Ok(utf8) = std::str::from_utf8(bytes) {
        return utf8.to_string();
    }
    let (decoded, _, _) = encoding_rs::EUC_KR.decode(bytes);
    decoded.into_owned()
}

/// 잡코리아 `_GI_List` 응답 HTML을 파싱하여 `RawJobItem` 목록으로 반환합니다.
///
/// - 목적: `tr.devloopArea` 내 `button.dev-scrap[data-brazeinfo]`의 파이프(`|`) 구분자(`제목|공고번호|gi_no|등록일|마감일|회사명|mem_sys`)를 안전하게 분할하고 상세 URL·근무지·마감일을 추출합니다.
/// - 입력/인자: `html` - 잡코리아 `_GI_List` 응답 HTML 문자열, `trace_id` - 분산 추적 식별자
/// - 반환값: 추출된 `Vec<RawJobItem>`
/// - 에러: 빈 HTML 입력 또는 셀렉터 오류 시 `CRAWL_WARN_PARSE_FAILED`
#[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
pub fn parse_jobkorea_html(html: &str, trace_id: &str) -> Result<Vec<RawJobItem>, AppError> {
    let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
    ensure_non_empty_html(html, "잡코리아", &resolved_trace_id)?;

    let document = Html::parse_document(html);
    let row_sel = compile_selector("tr.devloopArea", &resolved_trace_id)?;
    let scrap_sel = compile_selector("button.dev-scrap[data-brazeinfo]", &resolved_trace_id)?;
    let company_fallback_sel = compile_selector("td.tplCo a.link", &resolved_trace_id)?;
    let title_fallback_sel = compile_selector("td.tplTit div.titBx a.link", &resolved_trace_id)?;
    let cell_sel = compile_selector("td.tplTit p.etc span.cell", &resolved_trace_id)?;
    let date_sel = compile_selector("td.odd span.date", &resolved_trace_id)?;

    let mut items = Vec::new();
    for row in document.select(&row_sel) {
        let braze_raw = row
            .select(&scrap_sel)
            .next()
            .and_then(|btn| btn.value().attr("data-brazeinfo"))
            .unwrap_or_default();

        // 인덱스 초과 패닉을 원천 차단하기 위해 슬라이스 get()으로만 안전 접근합니다.
        let parts: Vec<&str> = braze_raw.split('|').collect();
        let title_from_braze = parts.first().copied().map(clean_text).unwrap_or_default();
        let external_id_from_braze = parts.get(1).copied().map(clean_text).unwrap_or_default();
        let deadline_from_braze = parts.get(4).copied().map(clean_text).unwrap_or_default();
        let company_from_braze = parts.get(5).copied().map(clean_text).unwrap_or_default();

        let external_id = if !external_id_from_braze.is_empty() {
            external_id_from_braze
        } else {
            row.value()
                .attr("data-gno")
                .map(clean_text)
                .unwrap_or_default()
        };

        let title = if !title_from_braze.is_empty() {
            title_from_braze
        } else {
            row.select(&title_fallback_sel)
                .next()
                .map(element_clean_text)
                .unwrap_or_default()
        };

        let company_name = if !company_from_braze.is_empty() {
            company_from_braze
        } else {
            row.select(&company_fallback_sel)
                .next()
                .map(element_clean_text)
                .unwrap_or_default()
        };

        if external_id.is_empty() || title.is_empty() || company_name.is_empty() {
            continue;
        }

        let detail_url = format!("https://www.jobkorea.co.kr/Recruit/GI_Read/{external_id}");

        // p.etc span.cell 중 경력/학력/고용형태 키워드를 제외한 실제 근무지 셀만 선택합니다.
        let location = row
            .select(&cell_sel)
            .map(element_clean_text)
            .find(|text| is_likely_location_cell(text))
            .and_then(|text| normalize_optional_text(Some(&text)));

        let deadline_text = row
            .select(&date_sel)
            .next()
            .map(element_clean_text)
            .filter(|s| !s.is_empty())
            .or(if deadline_from_braze.is_empty() {
                None
            } else {
                Some(deadline_from_braze)
            });
        let deadline = normalize_deadline(deadline_text.as_deref());

        items.push(RawJobItem {
            platform: "JOBKOREA".to_string(),
            external_id,
            company_name,
            title,
            detail_url,
            deadline,
            applicants_count: 0,
            location,
        });
    }

    Ok(items)
}

/// 인크루트 검색 결과 HTML을 파싱하여 `RawJobItem` 목록으로 반환합니다.
///
/// - 목적: `ul.c_row[jobno]` 컨테이너에서 공고 ID, 제목, 상세 URL, 기업명, 근무지, 마감일을 추출합니다.
/// - 입력/인자: `html` - 인크루트 검색 결과 HTML 문자열, `trace_id` - 분산 추적 식별자
/// - 반환값: 추출된 `Vec<RawJobItem>`
/// - 에러: 빈 HTML 입력 또는 셀렉터 오류 시 `CRAWL_WARN_PARSE_FAILED`
#[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
pub fn parse_incruit_html(html: &str, trace_id: &str) -> Result<Vec<RawJobItem>, AppError> {
    let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
    ensure_non_empty_html(html, "인크루트", &resolved_trace_id)?;

    let document = Html::parse_document(html);
    let row_sel = compile_selector("ul.c_row[jobno]", &resolved_trace_id)?;
    let link_sel = compile_selector(
        "div.cell_mid div.cl_top a[href*=\"jobdb_info/jobpost.asp?job=\"]",
        &resolved_trace_id,
    )?;
    let corp_sel = compile_selector("div.cell_first a.cpname", &resolved_trace_id)?;
    let corp_fallback_sel = compile_selector("div.cell_first", &resolved_trace_id)?;
    let loc_sel = compile_selector(
        "div.cell_mid div.cl_md span:first-child",
        &resolved_trace_id,
    )?;
    let date_sel = compile_selector(
        "div.cell_last div.cl_btm span:first-child",
        &resolved_trace_id,
    )?;
    let applicants_sel = compile_selector("div.cell_last div.cl_btm", &resolved_trace_id)?;
    let job_param_re = INCRUIT_JOB_PARAM_REGEX.get_or_init(|| {
        Regex::new(r"[?&]job=(\d+)").expect("인크루트 job 파라미터 정규식 컴파일에 실패했습니다")
    });

    let mut items = Vec::new();
    for row in document.select(&row_sel) {
        let link = row.select(&link_sel).next();
        let detail_url = link
            .and_then(|a| a.value().attr("href"))
            .map(str::trim)
            .unwrap_or_default()
            .to_string();

        let external_id = job_param_re
            .captures(&detail_url)
            .and_then(|caps| caps.get(1))
            .map(|m| m.as_str().to_string())
            .or_else(|| {
                row.value()
                    .attr("jobno")
                    .map(clean_text)
                    .filter(|v| !v.is_empty())
            })
            .unwrap_or_default();

        let title = link.map(element_clean_text).unwrap_or_default();
        let company_name = row
            .select(&corp_sel)
            .next()
            .or_else(|| row.select(&corp_fallback_sel).next())
            .map(element_clean_text)
            .unwrap_or_default();

        if external_id.is_empty()
            || title.is_empty()
            || company_name.is_empty()
            || detail_url.is_empty()
        {
            continue;
        }

        let location = normalize_optional_text(
            row.select(&loc_sel)
                .next()
                .map(element_clean_text)
                .as_deref(),
        );
        let deadline = normalize_deadline(
            row.select(&date_sel)
                .next()
                .map(element_clean_text)
                .as_deref(),
        );
        let applicants_raw = row
            .select(&applicants_sel)
            .next()
            .map(element_clean_text)
            .unwrap_or_default();
        let applicants_count = if applicants_raw.contains("지원") {
            extract_applicants_count(&applicants_raw)
        } else {
            0
        };

        items.push(RawJobItem {
            platform: "INCRUIT".to_string(),
            external_id,
            company_name,
            title,
            detail_url,
            deadline,
            applicants_count,
            location,
        });
    }

    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 사람인 실측 HTML 덤프(`fixtures/saramin_sample.html`) 파싱 결과를 검증합니다.
    #[test]
    fn saramin_fixture_parses_at_least_ten_complete_items() {
        let html = include_str!("../../../fixtures/saramin_sample.html");
        let items = parse_saramin_html(html, "test-saramin-001")
            .expect("사람인 픽스처 파싱에 실패했습니다");

        assert!(
            items.len() >= 10,
            "사람인 공고가 최소 10건 이상 추출되어야 합니다 (실제: {})",
            items.len()
        );
        for item in &items {
            assert_eq!(item.platform, "SARAMIN");
            assert!(!item.external_id.is_empty(), "external_id 누락");
            assert!(!item.company_name.is_empty(), "company_name 누락");
            assert!(!item.title.is_empty(), "title 누락");
            assert!(
                item.detail_url.starts_with("https://www.saramin.co.kr/"),
                "상세 URL 형식이 올바르지 않습니다: {}",
                item.detail_url
            );
        }
    }

    /// 잡코리아 실측 HTML 덤프(`fixtures/jobkorea_sample.html`)의 `data-brazeinfo` 파싱 결과를 검증합니다.
    #[test]
    fn jobkorea_fixture_parses_brazeinfo_without_panic() {
        let html = include_str!("../../../fixtures/jobkorea_sample.html");
        let items = parse_jobkorea_html(html, "test-jobkorea-001")
            .expect("잡코리아 픽스처 파싱에 실패했습니다");

        assert!(
            items.len() >= 10,
            "잡코리아 공고가 최소 10건 이상 추출되어야 합니다 (실제: {})",
            items.len()
        );
        for item in &items {
            assert_eq!(item.platform, "JOBKOREA");
            assert!(!item.external_id.is_empty(), "external_id 누락");
            assert!(!item.company_name.is_empty(), "company_name 누락");
            assert!(!item.title.is_empty(), "title 누락");
            assert_eq!(
                item.detail_url,
                format!(
                    "https://www.jobkorea.co.kr/Recruit/GI_Read/{}",
                    item.external_id
                )
            );
        }
    }

    /// 인크루트 실측 HTML 덤프(`fixtures/incruit_sample.html`) 파싱 결과를 검증합니다.
    #[test]
    fn incruit_fixture_parses_items_and_full_urls() {
        // 인크루트 응답은 EUC-KR 바이트를 포함하므로 decode_incruit_bytes로 UTF-8 변환 후 파싱합니다.
        let bytes = include_bytes!("../../../fixtures/incruit_sample.html");
        let html = decode_incruit_bytes(bytes);
        let items = parse_incruit_html(&html, "test-incruit-001")
            .expect("인크루트 픽스처 파싱에 실패했습니다");

        assert!(
            items.len() >= 10,
            "인크루트 공고가 최소 10건 이상 추출되어야 합니다 (실제: {})",
            items.len()
        );
        for item in &items {
            assert_eq!(item.platform, "INCRUIT");
            assert!(!item.external_id.is_empty(), "external_id 누락");
            assert!(!item.company_name.is_empty(), "company_name 누락");
            assert!(!item.title.is_empty(), "title 누락");
            assert!(
                item.detail_url.starts_with("https://"),
                "인크루트 상세 URL은 완성형 https URL이어야 합니다: {}",
                item.detail_url
            );
        }
    }

    /// 마감일 경계값("채용시 마감", "상시", 누락)과 지원자 수 추출 실패 방어를 검증합니다.
    #[test]
    fn deadline_and_applicants_boundary_cases_are_handled_safely() {
        let html = r#"
        <div class="item_recruit" value="99001">
            <h2 class="job_tit"><a href="/zf_user/jobs/relay/view?rec_idx=99001">백엔드 신입</a></h2>
            <div class="job_date"><span class="date">채용시 마감</span></div>
            <div class="job_condition"><span>서울 강남구</span></div>
            <strong class="corp_name"><a>(주)테스트</a></strong>
        </div>
        <div class="item_recruit" value="99002">
            <h2 class="job_tit"><a href="/zf_user/jobs/relay/view?rec_idx=99002">서버 개발자</a></h2>
            <div class="job_date"><span class="date">상시</span></div>
            <strong class="corp_name"><a>[유한] 샘플</a></strong>
        </div>
        <div class="item_recruit" value="99003">
            <h2 class="job_tit"><a href="/zf_user/jobs/relay/view?rec_idx=99003">플랫폼 엔지니어</a></h2>
            <strong class="corp_name"><a>누락회사</a></strong>
        </div>
        "#;

        let items = parse_saramin_html(html, "test-boundary-001").expect("경계값 파싱 실패");
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].deadline, None);
        assert_eq!(items[0].applicants_count, 0);
        assert_eq!(items[1].deadline, None);
        assert_eq!(items[1].location, None);
        assert_eq!(items[2].deadline, None);
        assert_eq!(items[2].applicants_count, 0);
    }

    /// 빈 문자열 및 깨진 HTML 입력 시 패닉 없이 `CRAWL_WARN_PARSE_FAILED` 또는 빈 벡터를 반환하는지 검증합니다.
    #[test]
    fn empty_and_broken_html_do_not_panic() {
        let empty_err = parse_saramin_html("   ", "trace-empty-1")
            .expect_err("빈 HTML은 CRAWL_WARN_PARSE_FAILED 에러를 반환해야 합니다");
        assert_eq!(empty_err.to_response().code, "CRAWL_WARN_PARSE_FAILED");

        let jk_empty_err = parse_jobkorea_html("", "trace-empty-2")
            .expect_err("잡코리아 빈 HTML은 CRAWL_WARN_PARSE_FAILED 에러를 반환해야 합니다");
        assert_eq!(jk_empty_err.to_response().code, "CRAWL_WARN_PARSE_FAILED");

        let inc_empty_err = parse_incruit_html("", "trace-empty-3")
            .expect_err("인크루트 빈 HTML은 CRAWL_WARN_PARSE_FAILED 에러를 반환해야 합니다");
        assert_eq!(inc_empty_err.to_response().code, "CRAWL_WARN_PARSE_FAILED");

        let broken_html = "<div><span>깨진 HTML<<<tr class=\"devloopArea\"><button class=\"dev-scrap\" data-brazeinfo=\"단독토큰\">";
        assert!(parse_saramin_html(broken_html, "trace-broken-1")
            .expect("깨진 HTML은 패닉 없이 빈 벡터를 반환해야 합니다")
            .is_empty());
        assert!(parse_jobkorea_html(broken_html, "trace-broken-2")
            .expect("불완전한 brazeinfo는 패닉 없이 건너뛰어야 합니다")
            .is_empty());
        assert!(parse_incruit_html(broken_html, "trace-broken-3")
            .expect("깨진 HTML은 패닉 없이 빈 벡터를 반환해야 합니다")
            .is_empty());
    }
}
