//! 3사 채용 플랫폼(사람인·잡코리아·인크루트) 검색 요청 URL 및 POST Form-Data 페이로드를 조립하는 헬퍼 모듈.

use crate::crawlers::career_mapper::{
    map_career_to_jobkorea_codes, map_career_to_saramin_params,
};
use crate::helpers::location_helper::PlatformLocationCodes;
use crate::models::CareerFilter;
use crate::utils::{error_util::AppError, trace_util};

/// 사람인 통합 검색 기본 엔드포인트 URL.
#[allow(dead_code)] // Task 04 Milestone 2 및 Task 05+ 크롤러 호출부에서 참조 예정
pub const SARAMIN_SEARCH_BASE_URL: &str = "https://www.saramin.co.kr/zf_user/search";

/// 잡코리아 공고 리스트 AJAX POST 기본 엔드포인트 URL.
#[allow(dead_code)] // Task 04 Milestone 2 및 Task 05+ 크롤러 호출부에서 참조 예정
pub const JOBKOREA_LIST_ENDPOINT: &str = "https://www.jobkorea.co.kr/Recruit/Home/_GI_List/";

/// 인크루트 채용 검색 기본 엔드포인트 URL.
#[allow(dead_code)] // Task 04 Milestone 2 및 Task 05+ 크롤러 호출부에서 참조 예정
pub const INCRUIT_SEARCH_BASE_URL: &str = "https://search.incruit.com/list/search.asp";

/// 검색 키워드의 앞뒤 공백을 제거하고 빈 문자열 여부를 검증합니다.
///
/// - 목적: 공백만 포함되거나 빈 키워드로 외부 검색 요청이 전송되는 것을 사전에 차단합니다.
/// - 입력/인자: `keyword` - 사용자가 입력한 원시 검색 키워드 문자열 슬라이스
/// - 반환값: 앞뒤 공백이 제거된 유효 키워드 문자열 슬라이스(`&str`)
/// - 에러: 키워드가 비어 있는 경우 `AppError::Validation`(`SYSTEM_FIELD_INVALID_KEYWORD`) 반환
#[allow(clippy::result_large_err)]
fn validate_and_trim_keyword(keyword: &str) -> Result<&str, AppError> {
    let trimmed = keyword.trim();
    if trimmed.is_empty() {
        return Err(AppError::validation(
            "INVALID_KEYWORD",
            "검색 키워드가 비어 있습니다.",
            trace_util::generate_trace_id(),
        ));
    }
    Ok(trimmed)
}

/// 기준 URL(Base URL)의 HTTP(S) 스킴 및 호스트 유효성을 검사하고 후행 슬래시(`/`)를 제거해 반환합니다.
///
/// - 목적: 테스트용 로컬 목 서버 URL이나 커스텀 엔드포인트 결합 시 잘못된 스킴·형식 오류를 즉시 검출합니다.
/// - 입력/인자: `base_url` - 검증할 기준 URL 문자열 슬라이스
/// - 반환값: 후행 `/`가 제거된 정규화 기준 URL 문자열(`String`)
/// - 에러: URL 파싱 실패, 호스트 누락, 또는 `http`/`https` 외 스킴인 경우 `AppError::Validation`(`SYSTEM_FIELD_INVALID_URL`) 반환
#[allow(clippy::result_large_err)]
fn validate_base_url(base_url: &str) -> Result<String, AppError> {
    let trimmed_url = base_url.trim();
    let parsed = reqwest::Url::parse(trimmed_url).map_err(|err| {
        AppError::validation(
            "INVALID_URL",
            format!("유효하지 않은 기준 URL입니다: {err}"),
            trace_util::generate_trace_id(),
        )
    })?;

    let scheme = parsed.scheme();
    if (scheme != "http" && scheme != "https") || !parsed.has_host() {
        return Err(AppError::validation(
            "INVALID_URL",
            "기준 URL은 호스트가 포함된 http 또는 https 주소여야 합니다.",
            trace_util::generate_trace_id(),
        ));
    }

    Ok(parsed.as_str().trim_end_matches('/').to_string())
}

/// 정제된 검색 키워드만 표준 퍼센트 인코딩(`application/x-www-form-urlencoded`)으로 변환합니다.
///
/// - 목적: 고정 쿼리 파라미터의 리터럴 쉼표(`,`)나 중복 키(`rgn2=18&rgn2=11`)를 변형하지 않으면서, 한글·공백·특수문자(`+`, `&`, `=`, `/`)를 안전하게 인코딩합니다.
/// - 입력/인자: `trimmed_keyword` - 공백이 제거된 검색 키워드 문자열 슬라이스
/// - 반환값: 퍼센트 인코딩이 완료된 단일 쿼리 값 문자열(`String`)
/// - 에러: 임시 URL 생성 또는 쿼리 추출 실패 시 `AppError::Internal` 반환
#[allow(clippy::result_large_err)]
fn encode_keyword_query_value(trimmed_keyword: &str) -> Result<String, AppError> {
    let dummy_url = reqwest::Url::parse_with_params("https://example.invalid/", [("k", trimmed_keyword)])
        .map_err(|err| {
            AppError::internal(
                "KEYWORD_ENCODE_FAILED",
                format!("검색 키워드 URL 인코딩에 실패했습니다: {err}"),
                trace_util::generate_trace_id(),
            )
        })?;

    dummy_url
        .query()
        .and_then(|q| q.strip_prefix("k="))
        .map(str::to_string)
        .ok_or_else(|| {
            AppError::internal(
                "KEYWORD_ENCODE_FAILED",
                "인코딩된 검색 키워드 쿼리 문자열을 추출하지 못했습니다.",
                trace_util::generate_trace_id(),
            )
        })
}

/// 기본 사람인 검색 엔드포인트(`SARAMIN_SEARCH_BASE_URL`)를 사용해 사람인 GET 검색 URL을 조립합니다.
///
/// - 목적: 수도권(`101000,102000`), 신입/경력(`1,2`, 최대 1년), 정규직(`1`) 필터가 고정 적용된 사람인 검색 URL을 생성합니다.
/// - 입력/인자: `keyword` - 검색할 키워드 문자열 슬라이스
/// - 반환값: 고정 필터와 퍼센트 인코딩된 키워드가 결합된 사람인 GET 검색 URL(`String`)
/// - 에러: `keyword`가 공백이거나 비어 있는 경우 `AppError::Validation`(`SYSTEM_FIELD_INVALID_KEYWORD`) 반환
#[allow(dead_code)] // Task 04 Milestone 2 및 Task 05+ 크롤러 호출부에서 사용 예정
#[allow(clippy::result_large_err)]
pub fn build_saramin_search_url(keyword: &str) -> Result<String, AppError> {
    build_saramin_search_url_with_base(SARAMIN_SEARCH_BASE_URL, keyword)
}

/// 지정한 기준 URL을 사용해 사람인 GET 검색 URL을 조립합니다.
///
/// - 목적: 운영 엔드포인트 외에 로컬 목 HTTP 서버 등 사용자 지정 기준 URL로 사람인 검색 URL을 생성합니다.
/// - 입력/인자: `base_url` - 사람인 검색 경로를 포함한 기준 URL, `keyword` - 검색할 키워드 문자열 슬라이스
/// - 반환값: `{base_url}?searchword={encoded_kw}&loc_mcd=101000,102000&exp_cd=1,2&exp_max=1&job_type=1` 형식의 URL(`String`)
/// - 에러: 기준 URL이 유효하지 않거나(`SYSTEM_FIELD_INVALID_URL`) 키워드가 비어 있는 경우(`SYSTEM_FIELD_INVALID_KEYWORD`) `AppError` 반환
#[allow(dead_code)] // Task 04 Milestone 2에서 SaraminCrawler::fetch_list가 호출 예정
#[allow(clippy::result_large_err)]
pub fn build_saramin_search_url_with_base(base_url: &str, keyword: &str) -> Result<String, AppError> {
    build_saramin_search_url_with_locations(
        base_url,
        keyword,
        &PlatformLocationCodes::default_seoul_gyeonggi(),
    )
}

/// 지정한 기준 URL과 동적 지역 코드(`PlatformLocationCodes`)를 사용해 사람인 GET 검색 URL을 조립합니다.
///
/// - 목적: `location_helper`가 정규화한 `saramin_codes`를 쉼표(`,`)로 결합해 `loc_mcd=` 파라미터에 주입합니다.
/// - 입력/인자: `base_url` - 기준 URL, `keyword` - 검색 키워드, `locations` - 3사 지역 코드 묶음
/// - 반환값: `{base_url}?searchword={encoded_kw}&loc_mcd={codes}&exp_cd=1,2&exp_max=1&job_type=1`
/// - 에러: 기준 URL 또는 키워드 검증 실패 시 `AppError` 반환
#[allow(clippy::result_large_err)]
pub fn build_saramin_search_url_with_locations(
    base_url: &str,
    keyword: &str,
    locations: &PlatformLocationCodes,
) -> Result<String, AppError> {
    let normalized_base = validate_base_url(base_url)?;
    let trimmed_kw = validate_and_trim_keyword(keyword)?;
    let encoded_kw = encode_keyword_query_value(trimmed_kw)?;
    let loc_mcd = if locations.saramin_codes.is_empty() {
        "101000,102000".to_string()
    } else {
        locations.saramin_codes.join(",")
    };

    Ok(format!(
        "{normalized_base}?searchword={encoded_kw}&loc_mcd={loc_mcd}&exp_cd=1,2&exp_max=1&job_type=1"
    ))
}

/// 지정한 기준 URL, 동적 지역 코드(`PlatformLocationCodes`), 통합 경력 조건(`CareerFilter`)을 사용해 사람인 GET 검색 URL을 조립합니다.
#[allow(clippy::result_large_err)]
pub fn build_saramin_search_url_with_filters(
    base_url: &str,
    keyword: &str,
    locations: &PlatformLocationCodes,
    career: &CareerFilter,
) -> Result<String, AppError> {
    let normalized_base = validate_base_url(base_url)?;
    let trimmed_kw = validate_and_trim_keyword(keyword)?;
    let encoded_kw = encode_keyword_query_value(trimmed_kw)?;
    let loc_mcd = if locations.saramin_codes.is_empty() {
        "101000,102000".to_string()
    } else {
        locations.saramin_codes.join(",")
    };
    let career_params = map_career_to_saramin_params(career);

    Ok(format!(
        "{normalized_base}?searchword={encoded_kw}&loc_mcd={loc_mcd}&exp_cd=1,2&{career_params}&job_type=1"
    ))
}

/// 잡코리아 AJAX 리스트 POST 요청에 전달할 결정적(ordered) Form-Data 키-값 쌍 목록을 조립합니다.
///
/// - 목적: 수도권(`I000,B000`), 신입(`1`), 정규직(`1`), 정렬(`20`), 페이지 크기(`40`) 고정 조건과 정제된 키워드를 `Vec<(&'static str, String)>` 순서대로 생성합니다.
/// - 입력/인자: `keyword` - 검색할 키워드 문자열 슬라이스
/// - 반환값: `reqwest::RequestBuilder::form`에 직접 전달 가능한 `Vec<(&'static str, String)>`
/// - 에러: `keyword`가 공백이거나 비어 있는 경우 `AppError::Validation`(`SYSTEM_FIELD_INVALID_KEYWORD`) 반환
#[allow(dead_code)] // Task 04 Milestone 2에서 JobKoreaCrawler::fetch_list가 호출 예정
#[allow(clippy::result_large_err)]
pub fn build_jobkorea_form_payload(keyword: &str) -> Result<Vec<(&'static str, String)>, AppError> {
    build_jobkorea_form_payload_with_locations(
        keyword,
        &PlatformLocationCodes::default_seoul_gyeonggi(),
    )
}

/// 동적 지역 코드(`PlatformLocationCodes`)를 반영해 잡코리아 AJAX POST Form-Data 페이로드를 조립합니다.
///
/// - 목적: `location_helper`가 정규화한 `jobkorea_codes`를 쉼표(`,`)로 결합해 `condition[local]`에 주입합니다.
/// - 입력/인자: `keyword` - 검색 키워드, `locations` - 3사 지역 코드 묶음
/// - 반환값: `reqwest::RequestBuilder::form` 전달용 키-값 쌍 벡터
/// - 에러: 키워드 검증 실패 시 `AppError` 반환
#[allow(clippy::result_large_err)]
pub fn build_jobkorea_form_payload_with_locations(
    keyword: &str,
    locations: &PlatformLocationCodes,
) -> Result<Vec<(&'static str, String)>, AppError> {
    let trimmed_kw = validate_and_trim_keyword(keyword)?;
    let local_codes = if locations.jobkorea_codes.is_empty() {
        "I000,B000".to_string()
    } else {
        locations.jobkorea_codes.join(",")
    };

    Ok(vec![
        ("condition[textinclude]", trimmed_kw.to_string()),
        ("condition[local]", local_codes),
        ("condition[career]", "1".to_string()),
        ("condition[jobtype]", "1".to_string()),
        ("order", "20".to_string()),
        ("pagesize", "40".to_string()),
    ])
}

/// 동적 지역 코드(`PlatformLocationCodes`)와 통합 경력 조건(`CareerFilter`)을 반영해 잡코리아 AJAX POST Form-Data 페이로드를 조립합니다.
#[allow(clippy::result_large_err)]
pub fn build_jobkorea_form_payload_with_filters(
    keyword: &str,
    locations: &PlatformLocationCodes,
    career: &CareerFilter,
) -> Result<Vec<(&'static str, String)>, AppError> {
    let trimmed_kw = validate_and_trim_keyword(keyword)?;
    let local_codes = if locations.jobkorea_codes.is_empty() {
        "I000,B000".to_string()
    } else {
        locations.jobkorea_codes.join(",")
    };
    let career_codes = map_career_to_jobkorea_codes(career);

    Ok(vec![
        ("condition[textinclude]", trimmed_kw.to_string()),
        ("condition[local]", local_codes),
        ("condition[career]", career_codes),
        ("condition[jobtype]", "1".to_string()),
        ("order", "20".to_string()),
        ("pagesize", "40".to_string()),
    ])
}

/// 지정한 잡코리아 도메인 기준 URL에 AJAX 공고 리스트 경로(`/Recruit/Home/_GI_List/`)를 결합해 반환합니다.
///
/// - 목적: 기본 호스트(`https://www.jobkorea.co.kr`) 또는 로컬 목 서버 주소로부터 잡코리아 POST 엔드포인트 URL을 일관되게 조립합니다.
/// - 입력/인자: `base_url` - 잡코리아 스킴과 호스트를 포함한 기준 URL
/// - 반환값: `{validated_base_url}/Recruit/Home/_GI_List/` 형식의 엔드포인트 URL(`String`)
/// - 에러: 기준 URL이 유효하지 않은 경우 `AppError::Validation`(`SYSTEM_FIELD_INVALID_URL`) 반환
#[allow(dead_code)] // Task 04 Milestone 2에서 JobKoreaCrawler::fetch_list가 호출 예정
#[allow(clippy::result_large_err)]
pub fn build_jobkorea_list_url_with_base(base_url: &str) -> Result<String, AppError> {
    let normalized_base = validate_base_url(base_url)?;
    Ok(format!("{normalized_base}/Recruit/Home/_GI_List/"))
}

/// 기본 인크루트 검색 엔드포인트(`INCRUIT_SEARCH_BASE_URL`)를 사용해 인크루트 GET 검색 URL을 조립합니다.
///
/// - 목적: 직종 검색(`col=job`), 수도권 중복 지역 키(`rgn2=18&rgn2=11`), 신입(`crr=1`), 정규직(`jobty=1`) 조건이 고정된 인크루트 검색 URL을 생성합니다.
/// - 입력/인자: `keyword` - 검색할 키워드 문자열 슬라이스
/// - 반환값: 고정 필터와 퍼센트 인코딩된 키워드가 결합된 인크루트 GET 검색 URL(`String`)
/// - 에러: `keyword`가 공백이거나 비어 있는 경우 `AppError::Validation`(`SYSTEM_FIELD_INVALID_KEYWORD`) 반환
#[allow(dead_code)] // Task 04 Milestone 2 및 Task 05+ 크롤러 호출부에서 사용 예정
#[allow(clippy::result_large_err)]
pub fn build_incruit_search_url(keyword: &str) -> Result<String, AppError> {
    build_incruit_search_url_with_base(INCRUIT_SEARCH_BASE_URL, keyword)
}

/// 지정한 기준 URL을 사용해 인크루트 GET 검색 URL을 조립합니다.
///
/// - 목적: 운영 엔드포인트 외에 로컬 목 HTTP 서버 등 사용자 지정 기준 URL로 `rgn2=18&rgn2=11` 중복 키를 보존한 인크루트 검색 URL을 생성합니다.
/// - 입력/인자: `base_url` - 인크루트 검색 경로를 포함한 기준 URL, `keyword` - 검색할 키워드 문자열 슬라이스
/// - 반환값: `{base_url}?col=job&kw={encoded_kw}&rgn2=18&rgn2=11&crr=1&jobty=1` 형식의 URL(`String`)
/// - 에러: 기준 URL이 유효하지 않거나(`SYSTEM_FIELD_INVALID_URL`) 키워드가 비어 있는 경우(`SYSTEM_FIELD_INVALID_KEYWORD`) `AppError` 반환
#[allow(dead_code)] // Task 04 Milestone 2에서 IncruitCrawler::fetch_list가 호출 예정
#[allow(clippy::result_large_err)]
pub fn build_incruit_search_url_with_base(
    base_url: &str,
    keyword: &str,
) -> Result<String, AppError> {
    let normalized_base = validate_base_url(base_url)?;
    let trimmed_kw = validate_and_trim_keyword(keyword)?;
    let encoded_kw = encode_keyword_query_value(trimmed_kw)?;

    Ok(format!(
        "{normalized_base}?col=job&kw={encoded_kw}&rgn2=18&rgn2=11&crr=1&jobty=1"
    ))
}

/// 지정한 기준 URL과 동적 지역 코드(`PlatformLocationCodes`)를 사용해 인크루트 GET 검색 URL을 조립합니다.
///
/// - 목적: `location_helper`가 정규화한 `incruit_codes`를 `rgn2={code}` 다중 쿼리로 결합해 인크루트 검색 URL을 생성합니다.
/// - 입력/인자: `base_url` - 기준 URL, `keyword` - 검색 키워드, `locations` - 3사 지역 코드 묶음
/// - 반환값: `{base_url}?col=job&kw={encoded_kw}&rgn2=...&crr=1&jobty=1` 형식의 URL
/// - 에러: 기준 URL 또는 키워드 검증 실패 시 `AppError` 반환
#[allow(clippy::result_large_err)]
pub fn build_incruit_search_url_with_locations(
    base_url: &str,
    keyword: &str,
    locations: &PlatformLocationCodes,
) -> Result<String, AppError> {
    let normalized_base = validate_base_url(base_url)?;
    let trimmed_kw = validate_and_trim_keyword(keyword)?;
    let encoded_kw = encode_keyword_query_value(trimmed_kw)?;

    let rgn_query = if locations.incruit_codes.is_empty() {
        "rgn2=18&rgn2=11".to_string()
    } else {
        locations
            .incruit_codes
            .iter()
            .map(|code| format!("rgn2={code}"))
            .collect::<Vec<_>>()
            .join("&")
    };

    Ok(format!(
        "{normalized_base}?col=job&kw={encoded_kw}&{rgn_query}&crr=1&jobty=1"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 사람인 기본 GET 검색 URL이 고정 파라미터(리터럴 쉼표 포함)와 트리밍된 키워드를 올바르게 조합하는지 검증합니다.
    ///
    /// - 목적: `build_saramin_search_url` 출력 문자열과 `reqwest::Url::query_pairs()` 파싱 결과가 명세와 일치함을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_build_saramin_search_url_exact_params_and_commas() {
        let url_str = build_saramin_search_url("  Rust  ").expect("사람인 검색 URL 조립 성공");
        assert_eq!(
            url_str,
            "https://www.saramin.co.kr/zf_user/search?searchword=Rust&loc_mcd=101000,102000&exp_cd=1,2&exp_max=1&job_type=1"
        );
        assert!(url_str.contains("loc_mcd=101000,102000"));
        assert!(url_str.contains("exp_cd=1,2"));

        let parsed = reqwest::Url::parse(&url_str).expect("유효한 URL이어야 합니다");
        let pairs: Vec<(String, String)> = parsed
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        assert_eq!(
            pairs,
            vec![
                ("searchword".to_string(), "Rust".to_string()),
                ("loc_mcd".to_string(), "101000,102000".to_string()),
                ("exp_cd".to_string(), "1,2".to_string()),
                ("exp_max".to_string(), "1".to_string()),
                ("job_type".to_string(), "1".to_string()),
            ]
        );
    }

    /// 잡코리아 POST Form-Data 페이로드와 엔드포인트 빌더가 순서와 고정 필터를 정확히 생성하는지 검증합니다.
    ///
    /// - 목적: `build_jobkorea_form_payload`가 결정적 `Vec<(&'static str, String)>` 순서와 `I000,B000` 등 고정 값을 반환하고, `build_jobkorea_list_url_with_base`가 후행 슬래시를 정리해 결합함을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_build_jobkorea_form_payload_and_list_url() {
        let payload = build_jobkorea_form_payload("  백엔드 개발자  ")
            .expect("잡코리아 Form-Data 페이로드 생성 성공");
        assert_eq!(
            payload,
            vec![
                ("condition[textinclude]", "백엔드 개발자".to_string()),
                ("condition[local]", "I000,B000".to_string()),
                ("condition[career]", "1".to_string()),
                ("condition[jobtype]", "1".to_string()),
                ("order", "20".to_string()),
                ("pagesize", "40".to_string()),
            ]
        );

        let default_endpoint = build_jobkorea_list_url_with_base("https://www.jobkorea.co.kr/")
            .expect("기본 잡코리아 엔드포인트 조립 성공");
        assert_eq!(default_endpoint, JOBKOREA_LIST_ENDPOINT);

        let mock_endpoint = build_jobkorea_list_url_with_base("http://127.0.0.1:45678")
            .expect("목 서버 잡코리아 엔드포인트 조립 성공");
        assert_eq!(mock_endpoint, "http://127.0.0.1:45678/Recruit/Home/_GI_List/");
    }

    /// 인크루트 기본 GET 검색 URL이 `rgn2=18&rgn2=11` 중복 쿼리 키와 고정 파라미터를 보존하는지 검증합니다.
    ///
    /// - 목적: `build_incruit_search_url`이 중복 `rgn2` 키를 덮어쓰지 않고 모두 유지함을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_build_incruit_search_url_preserves_duplicate_rgn2_keys() {
        let url_str = build_incruit_search_url("TypeScript").expect("인크루트 검색 URL 조립 성공");
        assert_eq!(
            url_str,
            "https://search.incruit.com/list/search.asp?col=job&kw=TypeScript&rgn2=18&rgn2=11&crr=1&jobty=1"
        );
        assert!(url_str.contains("rgn2=18&rgn2=11"));

        let parsed = reqwest::Url::parse(&url_str).expect("유효한 URL이어야 합니다");
        let rgn2_values: Vec<String> = parsed
            .query_pairs()
            .filter(|(k, _)| k == "rgn2")
            .map(|(_, v)| v.into_owned())
            .collect();
        assert_eq!(rgn2_values, vec!["18".to_string(), "11".to_string()]);
    }

    /// UTF-8 한글과 URL 특수문자(`C++`, `&`, `=`, `/`, 공백)가 사람인 및 인크루트 URL에서 안전하게 퍼센트 인코딩되고 왕복 디코딩되는지 검증합니다.
    ///
    /// - 목적: 특수문자가 쿼리 구분자로 오해석되지 않고 원본 검색어로 복원됨을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_utf8_hangul_and_special_character_encoding_roundtrip() {
        let samples = [
            ("백엔드 개발자", "%EB%B0%B1%EC%97%94%EB%93%9C+%EA%B0%9C%EB%B0%9C%EC%9E%90"),
            ("C++", "C%2B%2B"),
            ("A & B = C/D", "A+%26+B+%3D+C%2FD"),
        ];

        for (raw_kw, expected_encoded) in samples {
            let saramin_url =
                build_saramin_search_url(raw_kw).expect("특수문자 포함 사람인 URL 생성 성공");
            assert!(
                saramin_url.contains(&format!("searchword={expected_encoded}&")),
                "사람인 URL({saramin_url})에 인코딩된 키워드({expected_encoded})가 포함되어야 합니다"
            );
            let parsed_saramin =
                reqwest::Url::parse(&saramin_url).expect("사람인 URL 파싱 성공");
            let decoded_saramin = parsed_saramin
                .query_pairs()
                .find(|(k, _)| k == "searchword")
                .map(|(_, v)| v.into_owned());
            assert_eq!(decoded_saramin.as_deref(), Some(raw_kw));

            let incruit_url =
                build_incruit_search_url(raw_kw).expect("특수문자 포함 인크루트 URL 생성 성공");
            assert!(
                incruit_url.contains(&format!("kw={expected_encoded}&")),
                "인크루트 URL({incruit_url})에 인코딩된 키워드({expected_encoded})가 포함되어야 합니다"
            );
            let parsed_incruit =
                reqwest::Url::parse(&incruit_url).expect("인크루트 URL 파싱 성공");
            let decoded_incruit = parsed_incruit
                .query_pairs()
                .find(|(k, _)| k == "kw")
                .map(|(_, v)| v.into_owned());
            assert_eq!(decoded_incruit.as_deref(), Some(raw_kw));
        }
    }

    /// 공백 또는 빈 키워드 전달 시 `SYSTEM_FIELD_INVALID_KEYWORD` 검증 에러가 반환되는지 확인합니다.
    ///
    /// - 목적: 3사 빌더 모두 빈 키워드 입력에 대해 일관된 `AppError::Validation`과 유효한 `trace_id`를 반환함을 검증합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_blank_keyword_returns_validation_error() {
        for blank in ["", "   ", "\t\n"] {
            let err_saramin = build_saramin_search_url(blank)
                .expect_err("빈 키워드는 사람인 URL 조립 시 실패해야 합니다");
            assert_eq!(err_saramin.to_response().code, "SYSTEM_FIELD_INVALID_KEYWORD");
            assert_eq!(err_saramin.to_response().trace_id.len(), 36);

            let err_jobkorea = build_jobkorea_form_payload(blank)
                .expect_err("빈 키워드는 잡코리아 페이로드 조립 시 실패해야 합니다");
            assert_eq!(err_jobkorea.to_response().code, "SYSTEM_FIELD_INVALID_KEYWORD");

            let err_incruit = build_incruit_search_url(blank)
                .expect_err("빈 키워드는 인크루트 URL 조립 시 실패해야 합니다");
            assert_eq!(err_incruit.to_response().code, "SYSTEM_FIELD_INVALID_KEYWORD");
        }
    }

    /// 사용자 지정 기준 URL(`_with_base`)의 후행 슬래시 제거 및 잘못된 URL/스킴 차단 동작을 검증합니다.
    ///
    /// - 목적: 로컬 목 서버 HTTP URL이 정확히 결합되고, `ftp://`·상대경로·빈 URL이 `SYSTEM_FIELD_INVALID_URL`로 거부됨을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_custom_base_url_handling_and_validation() {
        let saramin_mock = build_saramin_search_url_with_base(
            "http://127.0.0.1:18080/zf_user/search/",
            "Rust",
        )
        .expect("커스텀 사람인 기준 URL 성공");
        assert_eq!(
            saramin_mock,
            "http://127.0.0.1:18080/zf_user/search?searchword=Rust&loc_mcd=101000,102000&exp_cd=1,2&exp_max=1&job_type=1"
        );

        let incruit_mock = build_incruit_search_url_with_base(
            "http://127.0.0.1:18081/list/search.asp/",
            "Rust",
        )
        .expect("커스텀 인크루트 기준 URL 성공");
        assert_eq!(
            incruit_mock,
            "http://127.0.0.1:18081/list/search.asp?col=job&kw=Rust&rgn2=18&rgn2=11&crr=1&jobty=1"
        );

        for invalid_url in ["", "   ", "/relative/path", "ftp://example.com/search", "not a url"] {
            let err_s = build_saramin_search_url_with_base(invalid_url, "Rust")
                .expect_err("잘못된 사람인 기준 URL은 거부되어야 합니다");
            assert_eq!(err_s.to_response().code, "SYSTEM_FIELD_INVALID_URL");

            let err_j = build_jobkorea_list_url_with_base(invalid_url)
                .expect_err("잘못된 잡코리아 기준 URL은 거부되어야 합니다");
            assert_eq!(err_j.to_response().code, "SYSTEM_FIELD_INVALID_URL");

            let err_i = build_incruit_search_url_with_base(invalid_url, "Rust")
                .expect_err("잘못된 인크루트 기준 URL은 거부되어야 합니다");
            assert_eq!(err_i.to_response().code, "SYSTEM_FIELD_INVALID_URL");
        }
    }
}
