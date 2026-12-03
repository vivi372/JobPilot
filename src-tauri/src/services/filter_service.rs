//! 1차 하드 룰(블랙리스트 키워드, 경력 초과·시니어 정규식, 빈 항목 방어) 필터링 서비스 모듈.

use std::sync::OnceLock;

use regex::Regex;

use crate::crawlers::RawJobItem;
use crate::models::QueryCrawlResult;
use crate::utils::error_util::{build_error_code, AppDomain, AppError, UxTag};
use crate::utils::trace_util;

/// 기본 블랙리스트 키워드 목록 (`app_settings.blacklist_keywords` 기본 시드와 동기화).
#[allow(dead_code)] // 바이너리 크레이트(main.rs)에서 직접 미참조 시 clippy -D warnings 허용
pub const DEFAULT_BLACKLIST_KEYWORDS: &[&str] = &[
    "국비",
    "KDT",
    "부트캠프",
    "교육생",
    "훈련생",
    "무료교육",
    "취업연계",
    "파견",
    "상주",
];

/// 5년 이상 경력 요구 및 과도한 경력 범위 공고를 탐지하기 위한 정규식 캐시.
static EXPERIENCE_CUT_REGEX: OnceLock<Regex> = OnceLock::new();

/// 팀장·리드·수석·책임연구원·임원·CTO 등 시니어 직급 공고를 탐지하기 위한 정규식 캐시.
static SENIOR_TITLE_REGEX: OnceLock<Regex> = OnceLock::new();

/// 5년 이상 경력 초과 패턴 정규식을 최초 1회 컴파일해 반환합니다.
///
/// - 목적: `"5년 이상"`, `"7년차 이상"`, `"5~10년"`, `"경력 5년"`, `"6년차"` 등 주니어 범위를 넘는 경력 요구 공고를 식별합니다.
/// - 입력/인자: 없음
/// - 반환값: 컴파일된 정적 `&'static Regex` 참조
/// - 에러: 정규식 리터럴 문법 오류 시 패닉(컴파일 가능한 정적 리터럴만 사용)
fn experience_cut_regex() -> &'static Regex {
    EXPERIENCE_CUT_REGEX.get_or_init(|| {
        // 선행 숫자·물결(~)·하이픈(-)을 배제해 "1~5년차", "3-5년차", "2025년차" 등의 오탐을 방지합니다.
        Regex::new(
            r"(?:^|[^\d~-])(?:[5-9]|[1-9]\d)\s*년(?:\s*차)?\s*(?:이상|초과|경력)|(?:^|[^\d~-])(?:[5-9]|[1-9]\d)\s*[~-]\s*\d+\s*년(?:\s*차)?|경력\s*(?:[5-9]|[1-9]\d)\s*(?:[~-]\s*\d+\s*)?년(?:\s*차)?|(?:^|[^\d~-])(?:[5-9]|[1-9]\d)\s*년\s*차",
        )
        .expect("경력 초과 1차 필터 정규식 컴파일에 실패했습니다")
    })
}

/// 시니어 직급 및 리드급 제목 패턴 정규식을 최초 1회 컴파일해 반환합니다.
///
/// - 목적: `"팀장급"`, `"팀장"`, `"리드급"`, `"테크 리드"`, `"책임연구원"`, `"수석"`, `"부장급"`, `"임원급"`, 독립 단어 `"CTO"`를 식별합니다.
/// - 입력/인자: 없음
/// - 반환값: 컴파일된 정적 `&'static Regex` 참조
/// - 에러: 정규식 리터럴 문법 오류 시 패닉(컴파일 가능한 정적 리터럴만 사용)
fn senior_title_regex() -> &'static Regex {
    SENIOR_TITLE_REGEX.get_or_init(|| {
        // 영문 CTO 주변에 ASCII 영숫자·밑줄 경계를 두어 "Vector", "Refactor", "Director" 오탐을 방지합니다.
        Regex::new(
            r"(?i)(?:팀장급|팀장|리드급|테크\s*리드|책임\s*연구원|수석\s*연구원|수석|부장급|임원급|(?:^|[^a-zA-Z0-9_])CTO(?:$|[^a-zA-Z0-9_]))",
        )
        .expect("시니어 직급 1차 필터 정규식 컴파일에 실패했습니다")
    })
}

/// 문자열이 무의미한 크롤링 자리표시자(`item_empty`)인지 대소문자 무관하게 판별합니다.
///
/// - 목적: 파서 단계에서 걸러지지 않은 플레이스홀더 텍스트가 랭킹 및 DB로 유입되는 것을 차단합니다.
/// - 입력/인자: `value` - 검사할 제목 또는 기업명 문자열 슬라이스
/// - 반환값: 앞뒤 공백 제거 후 `"item_empty"`와 일치하면 `true`, 아니면 `false`
/// - 에러: 없음
fn is_placeholder_empty(value: &str) -> bool {
    value.trim().eq_ignore_ascii_case("item_empty")
}

/// 블랙리스트 키워드 목록을 공백 제거 및 소문자화하여 재사용 가능한 슬라이스로 정규화합니다.
///
/// - 목적: 다수 공고 필터링 시 반복적인 문자열 트리밍과 소문자 변환 비용을 줄이고 빈 키워드 오매칭을 막습니다.
/// - 입력/인자: `blacklist_keywords` - 설정에서 조회한 원시 블랙리스트 키워드 슬라이스
/// - 반환값: 비어 있지 않고 소문자로 정규화된 키워드 `Vec<String>`
/// - 에러: 없음
fn normalize_blacklist_keywords(blacklist_keywords: &[String]) -> Vec<String> {
    blacklist_keywords
        .iter()
        .map(|kw| kw.trim().to_lowercase())
        .filter(|kw| !kw.is_empty())
        .collect()
}

/// 단일 원시 공고(`RawJobItem`)가 1차 하드 룰 필터를 통과할 수 있는지 판별합니다.
///
/// - 목적: 필수 필드 누락, 자리표시자(`item_empty`), 블랙리스트 키워드, 5년 이상 경력 및 시니어 직급 공고를 일관된 규칙으로 탈락시킵니다.
/// - 입력/인자: `item` - 검사 대상 원시 공고 참조, `normalized_blacklist` - 정규화된 소문자 블랙리스트 키워드 슬라이스
/// - 반환값: 모든 필터를 통과하면 `true`, 배제 대상이면 `false`
/// - 에러: 없음
fn should_keep_item(item: &RawJobItem, normalized_blacklist: &[String]) -> bool {
    // 1) 필수 식별자·제목·기업명이 비어 있거나 공백뿐인 공고는 즉시 배제합니다.
    if item.platform.trim().is_empty()
        || item.external_id.trim().is_empty()
        || item.title.trim().is_empty()
        || item.company_name.trim().is_empty()
    {
        return false;
    }

    // 2) 크롤링 플레이스홀더("item_empty")가 제목 또는 기업명에 들어가면 배제합니다.
    if is_placeholder_empty(&item.title) || is_placeholder_empty(&item.company_name) {
        return false;
    }

    // 3) 블랙리스트 키워드가 제목 또는 기업명에 부분 일치(대소문자 무관)하면 배제합니다.
    if !normalized_blacklist.is_empty() {
        let title_lower = item.title.to_lowercase();
        let company_lower = item.company_name.to_lowercase();
        if normalized_blacklist
            .iter()
            .any(|kw| title_lower.contains(kw) || company_lower.contains(kw))
        {
            return false;
        }
    }

    // 4) 5년 이상 경력 요구 및 시니어·관리자 직급 정규식에 매칭되는 제목은 배제합니다.
    !(experience_cut_regex().is_match(&item.title) || senior_title_regex().is_match(&item.title))
}

/// 채용 공고 목록에 대해 1차 하드 룰 필터링(블랙리스트·경력 컷·빈 항목 제거)을 수행하는 서비스.
#[derive(Debug, Default, Clone)]
pub struct FilterService;

impl FilterService {
    /// 새로운 `FilterService` 인스턴스를 생성합니다.
    ///
    /// - 목적: 상태 없는 1차 하드 룰 필터링 서비스를 초기화합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 초기화된 `FilterService`
    /// - 에러: 없음
    pub fn new() -> Self {
        Self
    }

    /// 단일 원시 공고 목록(`&[RawJobItem]`)에 1차 하드 룰 필터를 적용해 유효 공고만 반환합니다.
    ///
    /// - 목적: 블랙리스트 키워드, 5년 이상 경력/시니어 직급 정규식, 빈 필드 및 `item_empty` 항목을 제거하고 전원 탈락 시 경고 로그를 남깁니다.
    /// - 입력/인자: `items` - 필터링할 원시 공고 슬라이스, `blacklist_keywords` - 사용자 차단 키워드 목록, `trace_id` - 분산 추적 식별자
    /// - 반환값: 1차 필터를 통과한 `Vec<RawJobItem>` (전원 탈락 시 패닉 없이 빈 벡터 반환)
    /// - 에러: 없음(정상 규격상 `FILTER_WARN_ALL_DROPPED` 경고만 기록하고 `Ok` 반환)
    #[allow(dead_code)] // M3 오케스트레이션 전 및 단일 목록 직접 필터 경로 지원용 공개 메서드
    #[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
    #[tracing::instrument(skip(self), ret, err)]
    pub fn filter_items(
        &self,
        items: &[RawJobItem],
        blacklist_keywords: &[String],
        trace_id: &str,
    ) -> Result<Vec<RawJobItem>, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        let normalized_blacklist = normalize_blacklist_keywords(blacklist_keywords);
        let kept: Vec<RawJobItem> = items
            .iter()
            .filter(|item| should_keep_item(item, &normalized_blacklist))
            .cloned()
            .collect();

        // 입력 공고가 1건 이상이었으나 전원 탈락한 경우 FILTER_WARN_ALL_DROPPED 경고를 기록합니다.
        if !items.is_empty() && kept.is_empty() {
            let warn_code = build_error_code(AppDomain::Filter, UxTag::Warn, "ALL_DROPPED");
            tracing::warn!(
                code = %warn_code,
                trace_id = %resolved_trace_id,
                total_input = items.len(),
                "1차 하드 룰 필터링 결과 모든 공고가 배제되어 0건을 반환합니다."
            );
        }

        Ok(kept)
    }

    /// 다중 검색어 수집 결과(`&[QueryCrawlResult]`)를 쿼리별로 필터링하고 전체 수집/탈락 건수를 집계합니다.
    ///
    /// - 목적: RRF 랭킹 전 각 검색어 결과의 상대 노출 순서를 유지한 채 불량·고경력·블랙리스트 공고를 일괄 제거합니다.
    /// - 입력/인자: `query_results` - 쿼리별 원시 공고 묶음 슬라이스, `blacklist_keywords` - 차단 키워드 목록, `trace_id` - 분산 추적 식별자
    /// - 반환값: `(필터링된 QueryCrawlResult 목록, 총 입력 공고 수 total_fetched, 배제된 공고 수 filtered_count)` 튜플
    /// - 에러: 없음(전원 탈락 시에도 패닉 없이 `FILTER_WARN_ALL_DROPPED` 경고 로그 후 `Ok` 반환)
    #[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
    #[tracing::instrument(skip(self), ret, err)]
    pub fn filter_query_results(
        &self,
        query_results: &[QueryCrawlResult],
        blacklist_keywords: &[String],
        trace_id: &str,
    ) -> Result<(Vec<QueryCrawlResult>, usize, usize), AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        let normalized_blacklist = normalize_blacklist_keywords(blacklist_keywords);
        let mut total_fetched: usize = 0;
        let mut total_surviving: usize = 0;
        let mut filtered_results = Vec::with_capacity(query_results.len());

        // 쿼리별 조기 경고를 피하기 위해 전체 쿼리를 순회한 뒤 합산 생존 건수로 ALL_DROPPED를 판정합니다.
        for qr in query_results {
            total_fetched += qr.items.len();
            let surviving_items: Vec<RawJobItem> = qr
                .items
                .iter()
                .filter(|item| should_keep_item(item, &normalized_blacklist))
                .cloned()
                .collect();
            total_surviving += surviving_items.len();

            filtered_results.push(QueryCrawlResult {
                query: qr.query.clone(),
                items: surviving_items,
            });
        }

        let filtered_count = total_fetched.saturating_sub(total_surviving);
        if total_fetched > 0 && total_surviving == 0 {
            let warn_code = build_error_code(AppDomain::Filter, UxTag::Warn, "ALL_DROPPED");
            tracing::warn!(
                code = %warn_code,
                trace_id = %resolved_trace_id,
                total_fetched = total_fetched,
                filtered_count = filtered_count,
                "다중 검색어 1차 필터링 결과 모든 공고가 탈락하여 생존 공고가 0건입니다."
            );
        }

        Ok((filtered_results, total_fetched, filtered_count))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::EnvFilter;

    /// 테스트용 원시 공고(`RawJobItem`) 더미를 간편하게 생성합니다.
    ///
    /// - 목적: 테스트 케이스별 제목, 기업명, 플랫폼, 외부 ID만 지정해 가독성 높은 픽스처를 만듭니다.
    /// - 입력/인자: `platform` - 플랫폼명, `external_id` - 공고 ID, `company_name` - 기업명, `title` - 공고 제목
    /// - 반환값: 기본 URL과 메타값이 채워진 `RawJobItem`
    /// - 에러: 없음
    fn make_raw_item(
        platform: &str,
        external_id: &str,
        company_name: &str,
        title: &str,
    ) -> RawJobItem {
        RawJobItem {
            platform: platform.to_string(),
            external_id: external_id.to_string(),
            company_name: company_name.to_string(),
            title: title.to_string(),
            detail_url: format!("https://example.com/jobs/{external_id}"),
            deadline: None,
            applicants_count: 0,
            location: Some("서울".to_string()),
        }
    }

    /// 기본 블랙리스트 키워드 상수를 `Vec<String>`으로 변환해 반환합니다.
    ///
    /// - 목적: DB 기본 시드와 동일한 블랙리스트 목록으로 단위 테스트를 실행합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 기본 블랙리스트 `Vec<String>`
    /// - 에러: 없음
    fn default_blacklist_vec() -> Vec<String> {
        DEFAULT_BLACKLIST_KEYWORDS
            .iter()
            .map(|kw| (*kw).to_string())
            .collect()
    }

    /// 테스트 중 `JobPilotLogFormatter` 로그 출력을 메모리에 캡처하기 위한 공유 버퍼 라이터.
    #[derive(Clone)]
    struct SharedLogBuffer(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for SharedLogBuffer {
        /// 로그 바이트 슬라이스를 내부 공유 버퍼에 추가합니다.
        ///
        /// - 목적: `tracing::warn!` 출력 내용을 테스트 단언에서 검증할 수 있게 기록합니다.
        /// - 입력/인자: `buf` - 기록할 UTF-8 바이트 슬라이스
        /// - 반환값: 기록된 바이트 길이(`Ok(buf.len())`)
        /// - 에러: 뮤텍스 잠금 실패 시 패닉
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .expect("테스트 로그 버퍼 잠금 획득에 실패했습니다")
                .extend_from_slice(buf);
            Ok(buf.len())
        }

        /// 출력 버퍼를 플러시합니다.
        ///
        /// - 목적: `std::io::Write` 트레이트 구현 요구사항을 충족합니다.
        /// - 입력/인자: 없음
        /// - 반환값: 항상 `Ok(())`
        /// - 에러: 없음
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// [시나리오 1] 블랙리스트 키워드, 5년 이상 경력, 시니어 직급, 빈 필드/`item_empty`가 탈락하고 정상 주니어 공고가 통과하는지 검증합니다.
    ///
    /// - 목적: 1차 하드 룰 컷의 탈락 대상(`KDT 풀스택`, `국비지원 백엔드`, `7년차 이상 팀장`, `5년 이상 백엔드`, `5~10년`, `팀장급`, `리드급`, `책임연구원`, `수석`, `CTO`, 빈 값/`item_empty`)과 경계 통과 대상(`1~5년차`, `2025년차`, `Vector`, `Refactor` 등)을 모두 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn scenario1_hard_rule_cuts_blacklist_senior_empty_and_keeps_valid_junior_jobs() {
        let service = FilterService::new();
        let blacklist = default_blacklist_vec();

        // 탈락해야 하는 공고 목록
        let dropped_inputs = vec![
            make_raw_item("SARAMIN", "drop-1", "테스트교육", "KDT 풀스택 과정 모집"),
            make_raw_item("JOBKOREA", "drop-2", "국비아카데미", "국비지원 백엔드 개발자"),
            make_raw_item("INCRUIT", "drop-3", "주식회사알파", "7년차 이상 팀장급 서버 개발"),
            make_raw_item("SARAMIN", "drop-4", "베타테크", "5년 이상 백엔드 엔지니어"),
            make_raw_item("JOBKOREA", "drop-5", "감마소프트", "서버 개발자 (5~10년)"),
            make_raw_item("INCRUIT", "drop-6", "델타랩스", "백엔드 팀장급 채용"),
            make_raw_item("SARAMIN", "drop-7", "엡실론", "플랫폼 리드급 개발자"),
            make_raw_item("JOBKOREA", "drop-8", "제타연구원", "AI 책임연구원 모집"),
            make_raw_item("INCRUIT", "drop-9", "에타시스템", "수석 아키텍트"),
            make_raw_item("SARAMIN", "drop-10", "세타스타트업", "초기 멤버 CTO 모십니다"),
            make_raw_item("SARAMIN", "drop-11", "정상기업", "   "),
            make_raw_item("SARAMIN", "drop-12", "", "Rust 백엔드 개발자"),
            make_raw_item("", "drop-13", "정상기업", "Rust 백엔드 개발자"),
            make_raw_item("SARAMIN", "   ", "정상기업", "Rust 백엔드 개발자"),
            make_raw_item("SARAMIN", "drop-14", "item_empty", "백엔드 개발자"),
            make_raw_item("SARAMIN", "drop-15", "정상기업", "  ITEM_EMPTY "),
            make_raw_item("JOBKOREA", "drop-16", "kdt캠퍼스", "자바 웹 개발자"),
        ];

        // 통과해야 하는 정상 주니어 및 오탐 방지 경계 공고 목록
        let kept_inputs = vec![
            make_raw_item("SARAMIN", "keep-1", "로켓랩", "Rust 백엔드 신입 개발자"),
            make_raw_item("JOBKOREA", "keep-2", "클라우드원", "1~3년 백엔드 개발자"),
            make_raw_item("INCRUIT", "keep-3", "넥스트데이터", "서버 개발자 3년 이상"),
            make_raw_item("SARAMIN", "keep-4", "오픈스택", "주니어 백엔드 (1~5년차)"),
            make_raw_item("JOBKOREA", "keep-5", "퓨처스", "2025년차 공채 백엔드 개발자"),
            make_raw_item("INCRUIT", "keep-6", "벡터AI", "Vector DB 백엔드 엔지니어"),
            make_raw_item("SARAMIN", "keep-7", "리팩토링", "Refactor 플랫폼 서버 개발"),
        ];

        let mut mixed = dropped_inputs;
        mixed.extend(kept_inputs.clone());

        let survived = service
            .filter_items(&mixed, &blacklist, "trace-filter-s1")
            .expect("1차 필터링은 정상 케이스에서 에러를 반환하지 않아야 합니다");

        let survived_ids: Vec<&str> = survived
            .iter()
            .map(|item| item.external_id.as_str())
            .collect();
        let expected_ids: Vec<&str> = kept_inputs
            .iter()
            .map(|item| item.external_id.as_str())
            .collect();

        assert_eq!(survived_ids, expected_ids);
    }

    /// [시나리오 5] 모든 공고가 블랙리스트/하드 룰에 의해 탈락할 때 패닉 없이 빈 결과를 반환하고 `FILTER_WARN_ALL_DROPPED` 경고를 기록하는지 검증합니다.
    ///
    /// - 목적: `filter_items` 및 `filter_query_results`가 전원 탈락 시 `Ok` 0건 반환과 표준 경고 코드·`trace_id` 로깅을 수행함을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn scenario5_all_dropped_returns_empty_without_panic_and_logs_warning() {
        let _tracing_guard = trace_util::lock_tracing_for_test();
        let buffer = Arc::new(Mutex::new(Vec::new()));
        let writer_buf = SharedLogBuffer(Arc::clone(&buffer));

        let subscriber = tracing_subscriber::registry()
            .with(EnvFilter::new("info"))
            .with(trace_util::TraceIdLayer)
            .with(
                tracing_subscriber::fmt::layer()
                    .with_ansi(false)
                    .with_writer(move || writer_buf.clone())
                    .event_format(trace_util::JobPilotLogFormatter),
            );

        let service = FilterService::new();
        let blacklist = default_blacklist_vec();
        let trace_id = "trace-all-dropped-005";

        let all_bad_items = vec![
            make_raw_item("SARAMIN", "bad-1", "교육원", "KDT 풀스택"),
            make_raw_item("JOBKOREA", "bad-2", "아카데미", "국비지원 백엔드"),
            make_raw_item("INCRUIT", "bad-3", "시니어사", "7년차 이상 팀장"),
        ];

        let query_inputs = vec![
            QueryCrawlResult {
                query: "백엔드".to_string(),
                items: vec![all_bad_items[0].clone(), all_bad_items[1].clone()],
            },
            QueryCrawlResult {
                query: "Rust".to_string(),
                items: vec![all_bad_items[2].clone()],
            },
        ];

        tracing::subscriber::with_default(subscriber, || {
            let direct = service
                .filter_items(&all_bad_items, &blacklist, trace_id)
                .expect("전원 탈락 시 filter_items는 Ok를 반환해야 합니다");
            assert!(direct.is_empty());

            let (filtered_queries, total_fetched, filtered_count) = service
                .filter_query_results(&query_inputs, &blacklist, trace_id)
                .expect("전원 탈락 시 filter_query_results는 Ok를 반환해야 합니다");

            assert_eq!(total_fetched, 3);
            assert_eq!(filtered_count, 3);
            assert_eq!(filtered_queries.len(), 2);
            assert!(filtered_queries.iter().all(|qr| qr.items.is_empty()));
        });

        let log_output = String::from_utf8(
            buffer
                .lock()
                .expect("로그 버퍼 잠금 획득에 실패했습니다")
                .clone(),
        )
        .expect("로그 출력은 유효한 UTF-8이어야 합니다");

        assert!(
            log_output.contains("[WARN]"),
            "WARN 레벨 로그가 기록되어야 합니다: {log_output}"
        );
        assert!(
            log_output.contains("FILTER_WARN_ALL_DROPPED"),
            "FILTER_WARN_ALL_DROPPED 코드가 로그에 포함되어야 합니다: {log_output}"
        );
        assert!(
            log_output.contains(trace_id),
            "trace_id({trace_id})가 로그에 유지되어야 합니다: {log_output}"
        );
    }

    /// `filter_query_results`가 다중 쿼리 입력에서 `total_fetched`와 `filtered_count`를 정확히 집계하고 쿼리별 상대 순서를 보존하는지 검증합니다.
    ///
    /// - 목적: 빈 입력 처리, 부분 탈락 시 `total_fetched`/`filtered_count` 산술 정확성, 공백/빈 블랙리스트 키워드 무시 동작을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn filter_query_results_counts_and_preserves_per_query_order() {
        let service = FilterService::new();
        // 빈 문자열이나 공백 블랙리스트가 있어도 모든 공고가 오차단되지 않아야 합니다.
        let blacklist = vec!["".to_string(), "   ".to_string(), "국비".to_string()];

        // 빈 입력은 패닉이나 경고 없이 0건으로 처리되어야 합니다.
        let (empty_res, empty_total, empty_filtered) = service
            .filter_query_results(&[], &blacklist, "trace-empty-qr")
            .expect("빈 쿼리 목록 필터링은 Ok를 반환해야 합니다");
        assert!(empty_res.is_empty());
        assert_eq!(empty_total, 0);
        assert_eq!(empty_filtered, 0);

        let query_results = vec![
            QueryCrawlResult {
                query: "백엔드".to_string(),
                items: vec![
                    make_raw_item("SARAMIN", "q1-1", "정상기업A", "Rust 주니어 백엔드"),
                    make_raw_item("SARAMIN", "q1-2", "국비기관", "자바 개발자 모집"),
                    make_raw_item("JOBKOREA", "q1-3", "정상기업B", "백엔드 2년차"),
                ],
            },
            QueryCrawlResult {
                query: "Rust".to_string(),
                items: vec![
                    make_raw_item("INCRUIT", "q2-1", "시니어사", "5년 이상 Rust 개발자"),
                    make_raw_item("SARAMIN", "q2-2", "정상기업C", "신입 Rust 서버 엔지니어"),
                ],
            },
        ];

        let (filtered_queries, total_fetched, filtered_count) = service
            .filter_query_results(&query_results, &blacklist, "")
            .expect("다중 쿼리 필터링은 성공해야 합니다");

        assert_eq!(total_fetched, 5);
        assert_eq!(filtered_count, 2);
        assert_eq!(filtered_queries.len(), 2);
        assert_eq!(filtered_queries[0].query, "백엔드");
        assert_eq!(
            filtered_queries[0]
                .items
                .iter()
                .map(|i| i.external_id.as_str())
                .collect::<Vec<_>>(),
            vec!["q1-1", "q1-3"]
        );
        assert_eq!(filtered_queries[1].query, "Rust");
        assert_eq!(
            filtered_queries[1]
                .items
                .iter()
                .map(|i| i.external_id.as_str())
                .collect::<Vec<_>>(),
            vec!["q2-2"]
        );
    }
}
