//! 크롤링 원시 텍스트 정제, HTML 태그 제거, 지원자 수 숫자 추출을 담당하는 도메인 보조 헬퍼 모듈.

use std::sync::OnceLock;

use chrono::{Datelike, Duration, Local, NaiveDate};
use regex::Regex;

/// 지원자 수 문자열에서 숫자를 추출하기 위한 정적 정규식 캐시.
static APPLICANTS_REGEX: OnceLock<Regex> = OnceLock::new();
/// 연도 포함 날짜(`YYYY-MM-DD`, `YYYY.MM.DD`, `YYYY/MM/DD`) 추출 정규식 캐시.
static FULL_DATE_REGEX: OnceLock<Regex> = OnceLock::new();
/// 월/일만 포함된 날짜(`~ 12/29(화)`, `12.04`) 추출 정규식 캐시.
static MONTH_DAY_REGEX: OnceLock<Regex> = OnceLock::new();
/// `D-3`, `D-DAY` 상대 일수 추출 정규식 캐시.
static D_DAY_REGEX: OnceLock<Regex> = OnceLock::new();

/// HTML 태그 잔여물과 줄바꿈·탭·연속 공백을 정제하여 단일 공백 기반 문자열로 반환합니다.
///
/// - 목적: 크롤링한 기업명, 공고 제목, 근무지, 마감일 텍스트에서 불필요한 개행과 중복 공백을 제거하되 `[기획]`, `(주)` 같은 브래킷 표기는 손상 없이 유지합니다.
/// - 입력/인자: `raw` - 정제할 원본 문자열 슬라이스
/// - 반환값: 앞뒤 공백이 제거되고 연속 공백이 단일 공백으로 치환된 `String`
/// - 에러: 없음
pub fn clean_text(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len());
    let mut prev_was_whitespace = true;

    for ch in raw.chars() {
        if ch.is_whitespace() {
            if !prev_was_whitespace {
                cleaned.push(' ');
                prev_was_whitespace = true;
            }
        } else {
            cleaned.push(ch);
            prev_was_whitespace = false;
        }
    }

    if cleaned.ends_with(' ') {
        cleaned.pop();
    }

    cleaned
}

/// 선택적 텍스트를 정제한 뒤 공백만 남은 경우 `None`으로 정규화합니다.
///
/// - 목적: 마감일이나 근무지 텍스트가 비어 있거나 공백만 있는 경우 결측치(`None`)로 일관되게 처리합니다.
/// - 입력/인자: `raw` - 선택적 원본 문자열 슬라이스
/// - 반환값: 정제된 문자열이 비어 있지 않으면 `Some(String)`, 비어 있으면 `None`
/// - 에러: 없음
pub fn normalize_optional_text(raw: Option<&str>) -> Option<String> {
    raw.map(clean_text).filter(|text| !text.is_empty())
}

/// 마감일 텍스트에서 무의미하거나 상시/채용시 표기만 있는 경우를 걸러 선택적 문자열로 반환합니다.
///
/// - 목적: `"채용시 마감"`, `"채용시"`, `"상시"`, `"상시채용"` 또는 빈 문자열은 `None`으로 안전 처리하고, 구체적인 마감 날짜 표현만 `Some(String)`으로 반환합니다.
/// - 입력/인자: `raw` - 선택적 마감일 원본 문자열 슬라이스
/// - 반환값: 유효한 마감일 텍스트이면 `Some(String)`, 상시/채용시/누락이면 `None`
/// - 에러: 없음
pub fn normalize_deadline(raw: Option<&str>) -> Option<String> {
    normalize_deadline_with_base(raw, Local::now().date_naive())
}

/// 기준 날짜(`base_date`)를 바탕으로 다양한 채용 사이트 마감일 표기를 `YYYY-MM-DD` 절대 날짜로 정규화합니다.
///
/// - 목적: `"오늘 마감"`, `"내일 마감"`, `"D-3"`, `"~ 12/29(화)"` 등 상대·약식 표기를 DB 저장 시점에 절대 날짜(`YYYY-MM-DD`)로 확정하여,
///   며칠 뒤 조회 시에도 프론트엔드 `formatDeadlineDisplay`가 오늘 날짜 기준으로 정확한 D-Day/마감 여부를 계산하도록 보장합니다.
/// - 입력/인자: `raw` - 원시 마감일 문자열, `base_date` - 크롤링 시점 기준 로컬 날짜
/// - 반환값: 상시/채용시/공백이면 `None`, 날짜 변환 가능 시 `Some("YYYY-MM-DD")`, 미상 형식이면 정제된 원문
/// - 에러: 없음
pub fn normalize_deadline_with_base(raw: Option<&str>, base_date: NaiveDate) -> Option<String> {
    let text = normalize_optional_text(raw)?;
    let compact = text.replace(' ', "");
    if matches!(
        compact.as_str(),
        "채용시" | "채용시마감" | "상시" | "상시채용" | "상시모집" | "수시채용" | "-"
    ) {
        return None;
    }

    let upper_compact = compact.to_uppercase();
    if compact.contains("오늘마감")
        || compact.contains("금일마감")
        || upper_compact == "D-DAY"
        || upper_compact == "D-0"
    {
        return Some(base_date.format("%Y-%m-%d").to_string());
    }
    if compact.contains("내일마감") {
        return Some((base_date + Duration::days(1)).format("%Y-%m-%d").to_string());
    }
    if compact.contains("모레마감") {
        return Some((base_date + Duration::days(2)).format("%Y-%m-%d").to_string());
    }

    // 1) "YYYY-MM-DD", "YYYY.MM.DD", "YYYY/MM/DD" 우선 파싱
    let full_re = FULL_DATE_REGEX.get_or_init(|| {
        Regex::new(r"(\d{4})[-./](\d{1,2})[-./](\d{1,2})")
            .expect("연도 포함 날짜 정규식 컴파일에 실패했습니다")
    });
    if let Some(caps) = full_re.captures(&text) {
        if let (Ok(y), Ok(m), Ok(d)) = (
            caps[1].parse::<i32>(),
            caps[2].parse::<u32>(),
            caps[3].parse::<u32>(),
        ) {
            if let Some(date) = NaiveDate::from_ymd_opt(y, m, d) {
                return Some(date.format("%Y-%m-%d").to_string());
            }
        }
    }

    // 2) "D-3", "D-7 (12/10)" 형태 파싱
    let d_day_re = D_DAY_REGEX.get_or_init(|| {
        Regex::new(r"(?i)\bD-(\d+)\b").expect("D-Day 정규식 컴파일에 실패했습니다")
    });
    if let Some(caps) = d_day_re.captures(&text) {
        if let Ok(days) = caps[1].parse::<i64>() {
            return Some((base_date + Duration::days(days)).format("%Y-%m-%d").to_string());
        }
    }

    // 3) "~ 12/29(화)", "01.15(수)" 등 월/일 표기 파싱 (연말->연초 넘김 보정 포함)
    let md_re = MONTH_DAY_REGEX.get_or_init(|| {
        Regex::new(r"(\d{1,2})[./](\d{1,2})").expect("월/일 정규식 컴파일에 실패했습니다")
    });
    if let Some(caps) = md_re.captures(&text) {
        if let (Ok(m), Ok(d)) = (caps[1].parse::<u32>(), caps[2].parse::<u32>()) {
            let mut inferred_year = base_date.year();
            if base_date.month() >= 11 && m <= 2 {
                inferred_year += 1;
            } else if base_date.month() <= 2 && m >= 11 {
                inferred_year -= 1;
            }
            if let Some(date) = NaiveDate::from_ymd_opt(inferred_year, m, d) {
                return Some(date.format("%Y-%m-%d").to_string());
            }
        }
    }

    Some(text)
}

/// `"12명 지원"`, `"지원자 5"` 등의 문자열에서 지원자 수 정수를 추출합니다.
///
/// - 목적: 실시간 지원자 수 텍스트에서 쉼표가 포함될 수 있는 숫자 토큰을 파싱해 `i32`로 변환하며, 추출 불가 시 `0`을 반환합니다.
/// - 입력/인자: `raw` - 지원자 수 관련 원본 문자열 슬라이스
/// - 반환값: 파싱된 지원자 수 (`i32`, 파싱 실패 또는 미포함 시 `0`)
/// - 에러: 없음
pub fn extract_applicants_count(raw: &str) -> i32 {
    let cleaned = clean_text(raw);
    if cleaned.is_empty() {
        return 0;
    }

    let regex = APPLICANTS_REGEX.get_or_init(|| {
        Regex::new(r"(\d[\d,]*)").expect("지원자 수 추출 정규식 컴파일에 실패했습니다")
    });

    regex
        .captures(&cleaned)
        .and_then(|caps| caps.get(1))
        .map(|matched| matched.as_str().replace(',', ""))
        .and_then(|digits| digits.parse::<i32>().ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 개행·탭·중복 공백 제거 및 `[기획]`/`(주)` 브래킷 보존 여부를 검증합니다.
    #[test]
    fn clean_text_normalizes_whitespace_and_preserves_brackets() {
        let input = "  \n\t(주)테스트\t\t[기획]   백엔드   개발자\r\n  ";
        assert_eq!(clean_text(input), "(주)테스트 [기획] 백엔드 개발자");
        assert_eq!(clean_text("   \n\t  "), "");
    }

    /// 마감일 경계값("채용시 마감", "상시", 누락)이 `None`으로 안전 처리되는지 검증합니다.
    #[test]
    fn normalize_deadline_handles_open_ended_and_missing_values() {
        let base = NaiveDate::from_ymd_opt(2026, 12, 4).expect("유효한 기준 날짜");
        assert_eq!(normalize_deadline_with_base(None, base), None);
        assert_eq!(normalize_deadline_with_base(Some("   "), base), None);
        assert_eq!(normalize_deadline_with_base(Some("채용시 마감"), base), None);
        assert_eq!(normalize_deadline_with_base(Some("상시"), base), None);
        assert_eq!(normalize_deadline_with_base(Some("상시채용"), base), None);

        assert_eq!(
            normalize_deadline_with_base(Some("오늘 마감"), base),
            Some("2026-12-04".to_string())
        );
        assert_eq!(
            normalize_deadline_with_base(Some("내일 마감"), base),
            Some("2026-12-05".to_string())
        );
        assert_eq!(
            normalize_deadline_with_base(Some("D-3"), base),
            Some("2026-12-07".to_string())
        );
        assert_eq!(
            normalize_deadline_with_base(Some("  ~ 12/29(화) \n "), base),
            Some("2026-12-29".to_string())
        );
        assert_eq!(
            normalize_deadline_with_base(Some("~ 01/15(금)"), base),
            Some("2027-01-15".to_string())
        );
    }

    /// 지원자 수 문자열 추출 및 실패 시 기본값 `0` 반환을 검증합니다.
    #[test]
    fn extract_applicants_count_parses_numbers_and_defaults_to_zero() {
        assert_eq!(extract_applicants_count("12명 지원"), 12);
        assert_eq!(extract_applicants_count("지원자 5"), 5);
        assert_eq!(extract_applicants_count("총 1,234명 지원"), 1234);
        assert_eq!(extract_applicants_count("지원자 정보 없음"), 0);
        assert_eq!(extract_applicants_count(""), 0);
    }
}
