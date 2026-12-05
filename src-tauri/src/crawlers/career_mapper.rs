//! 통합 경력 조건(`CareerFilter`)을 사람인·잡코리아 검색 쿼리 파라미터로 변환하는 순수 함수 모듈.
//!
//! - 목적: HTTP 요청이나 DB I/O 없이 `CareerFilter` 입력만으로 양대 플랫폼 경력 쿼리를 결정적으로 생성합니다.

use crate::models::CareerFilter;

/// 잡코리아 경력 구간 코드(1~8)와 연차 범위 정의 테이블.
///
/// - `1`: 신입 (`include_newbie == true` 또는 `career_min == 0`)
/// - `2`~`6`: 닫힌 연차 구간 `[min, max]`와의 교집합 판별
/// - `7`: 21년 이상 (`career_max == None` 또는 `u_max >= 21`)
/// - `8`: 경력무관 (`include_irrelevant == true`)
const JOBKOREA_YEAR_BUCKETS: [(&str, u8, u8); 5] = [
    ("2", 1, 3),
    ("3", 4, 6),
    ("4", 7, 9),
    ("5", 10, 15),
    ("6", 16, 20),
];

/// 사용자 경력 조건의 최소·최대 연차를 안전하게 정규화합니다.
///
/// - 목적: `career_min`은 `0..=20` 범위로 제한하고, `career_max`가 `career_min`보다 작은 경우 `career_min` 이상으로 보정합니다.
fn normalize_range(filter: &CareerFilter) -> (u8, Option<u8>) {
    let min_years = filter.career_min.min(20);
    let max_years = filter.career_max.map(|max_val| max_val.clamp(min_years.max(1), 20));
    (min_years, max_years)
}

/// `CareerFilter`를 사람인 검색 URL용 경력 쿼리 조각으로 변환합니다.
///
/// - 목적: `exp_min={career_min}`, `exp_max={career_max}`(상한 존재 시), `exp_none=y`(경력무관 포함 시)를 조합해 반환합니다.
/// - 참고: 사람인 검색 URL의 `exp_cd=1,2`는 호출부(`query_builder_helper`)에서 기본 고정으로 함께 전달합니다.
pub fn map_career_to_saramin_params(filter: &CareerFilter) -> String {
    let (min_years, max_years) = normalize_range(filter);
    let mut parts = vec![format!("exp_min={min_years}")];

    if let Some(max_val) = max_years {
        parts.push(format!("exp_max={max_val}"));
    }

    if filter.include_irrelevant {
        parts.push("exp_none=y".to_string());
    }

    parts.join("&")
}

/// `CareerFilter`를 잡코리아 `condition[career]` 쉼표 결합 코드 문자열로 변환합니다.
///
/// - 목적: 사용자 지정 구간 `[U_min, U_max]`(`career_max == None`이면 `∞`)와 잡코리아 구간 `[B_min, B_max]`의
///   교집합 판별식(`U_min <= B_max && U_max >= B_min`)으로 겹치는 코드를 모두 수집해 쉼표로 연결합니다.
pub fn map_career_to_jobkorea_codes(filter: &CareerFilter) -> String {
    let (u_min, max_opt) = normalize_range(filter);
    let u_max = max_opt.unwrap_or(u8::MAX);
    let mut codes: Vec<&'static str> = Vec::new();

    // 1) 신입(1): 신입 포함 체크 또는 최소 경력이 0년인 경우
    if filter.include_newbie || u_min == 0 {
        codes.push("1");
    }

    // 2) 연차 구간(2~6): 사용자 구간 [U_min, U_max]와 각 구간 [B_min, B_max]가 겹칠 때 포함
    for &(code, bucket_min, bucket_max) in &JOBKOREA_YEAR_BUCKETS {
        if u_min <= bucket_max && u_max >= bucket_min {
            codes.push(code);
        }
    }

    // 3) 21년 이상(7): 최대 연차가 제한 없음(None)이거나 21년 이상까지 허용될 때 포함
    if max_opt.is_none() || u_max >= 21 {
        codes.push("7");
    }

    // 4) 경력무관(8): 경력무관 포함 체크 시 추가
    if filter.include_irrelevant {
        codes.push("8");
    }

    // 방어적 폴백: 어떤 코드도 선택되지 않은 경우 경력무관(8)으로 폴백
    if codes.is_empty() {
        codes.push("8");
    }

    codes.join(",")
}

/// `CareerFilter`로부터 `(saramin_query, jobkorea_query)` 튜플을 생성합니다.
///
/// - 반환값:
///   - `.0`: 사람인 쿼리 조각 (예: `"exp_min=0&exp_max=5&exp_none=y"`)
///   - `.1`: 잡코리아 `condition[career]` 쿼리 (예: `"condition[career]=1,2,3,8"`)
#[allow(dead_code)] // 순수 매퍼 통합 진입점 및 단위 테스트 검증용
pub fn map_career_queries(filter: &CareerFilter) -> (String, String) {
    let saramin_query = map_career_to_saramin_params(filter);
    let jobkorea_codes = map_career_to_jobkorea_codes(filter);
    (saramin_query, format!("condition[career]={jobkorea_codes}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 시나리오 1: 주니어 케이스 (1~3년, 신입 미포함, 경력무관 미포함).
    #[test]
    fn test_career_mapper_junior_1_to_3_years() {
        let filter = CareerFilter {
            career_min: 1,
            career_max: Some(3),
            include_newbie: false,
            include_irrelevant: false,
        };

        let (saramin_query, jobkorea_query) = map_career_queries(&filter);
        assert_eq!(saramin_query, "exp_min=1&exp_max=3");
        assert_eq!(jobkorea_query, "condition[career]=2");
    }

    /// 시나리오 2: 풀스택 주니어 케이스 (0~5년, 신입 포함, 경력무관 포함).
    #[test]
    fn test_career_mapper_fullstack_junior_0_to_5_years() {
        let filter = CareerFilter {
            career_min: 0,
            career_max: Some(5),
            include_newbie: true,
            include_irrelevant: true,
        };

        let (saramin_query, jobkorea_query) = map_career_queries(&filter);
        assert_eq!(saramin_query, "exp_min=0&exp_max=5&exp_none=y");
        assert_eq!(jobkorea_query, "condition[career]=1,2,3,8");
    }

    /// 시나리오 3: 시니어 케이스 (10년 이상 제한 없음, 신입 미포함, 경력무관 미포함).
    #[test]
    fn test_career_mapper_senior_10_plus_unbounded() {
        let filter = CareerFilter {
            career_min: 10,
            career_max: None,
            include_newbie: false,
            include_irrelevant: false,
        };

        let (saramin_query, jobkorea_query) = map_career_queries(&filter);
        assert_eq!(saramin_query, "exp_min=10");
        assert_eq!(jobkorea_query, "condition[career]=5,6,7");
    }
}
