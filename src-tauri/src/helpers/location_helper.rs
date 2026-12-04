//! 3사(사람인·잡코리아·인크루트) 지역 코드 매핑 사전 로드 및 사용자 선호 지역 정규화 헬퍼 모듈.

use std::collections::HashSet;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

/// 컴파일 타임에 바이너리에 내장되는 3사 통합 지역 코드 매핑 사전 JSON 원문.
const LOCATION_CODES_JSON: &str = include_str!("../../fixtures/location_codes.json");

/// 광역 시/도 단위 지역 매핑 항목 DTO.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TopRegionItem {
    /// 광역 시/도 이름 (예: `"서울"`, `"경기"`).
    pub name: String,
    /// 사람인 지역 코드 (복수 코드는 쉼표 구분 가능).
    #[serde(default)]
    pub saramin: Option<String>,
    /// 잡코리아 지역 코드.
    #[serde(default)]
    pub jobkorea: Option<String>,
    /// 인크루트 상위 지역 코드(`rgn2`).
    #[serde(default)]
    pub incruit: Option<String>,
}

/// 시/군/구 단위 세부 지역 매핑 항목 DTO.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct LocationItem {
    /// 상위 광역 시/도 이름 (예: `"서울"`, `"경기"`).
    pub parent: String,
    /// 세부 시/군/구 이름 (예: `"강남구"`, `"성남시 분당구"`).
    pub name: String,
    /// 사람인 지역 코드 (예: `"101010"`).
    #[serde(default)]
    pub saramin: Option<String>,
    /// 잡코리아 지역 코드 (예: `"I010"`).
    #[serde(default)]
    pub jobkorea: Option<String>,
    /// 인크루트 지역 코드 (예: `"1101"`).
    #[serde(default)]
    pub incruit: Option<String>,
}

/// 통합 지역 코드 JSON 루트 구조체.
#[derive(Debug, Clone, Deserialize)]
struct LocationCatalog {
    /// 광역 시/도 목록.
    top_regions: Vec<TopRegionItem>,
    /// 세부 시/군/구 목록.
    sub_regions: Vec<LocationItem>,
}

/// 3사 채용 플랫폼 검색 쿼리에 주입할 정규화된 지역 코드 묶음 DTO.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PlatformLocationCodes {
    /// 사람인 `loc_mcd` 파라미터용 코드 목록.
    pub saramin_codes: Vec<String>,
    /// 잡코리아 `condition[local]` 파라미터용 코드 목록.
    pub jobkorea_codes: Vec<String>,
    /// 인크루트 `rgn2` 반복 파라미터용 코드 목록.
    pub incruit_codes: Vec<String>,
}

impl PlatformLocationCodes {
    /// 매핑 실패 또는 미입력 시 적용되는 서울·경기 기본 지역 코드 묶음을 반환합니다.
    ///
    /// - 목적: 기존 Task 04와 동일한 수도권 기본값(`101000,102000` / `I000,B000` / `11,18`)을 보장합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 서울·경기 기본 코드가 채워진 `PlatformLocationCodes`
    /// - 에러: 없음
    pub fn default_seoul_gyeonggi() -> Self {
        Self {
            saramin_codes: vec!["101000".to_string(), "102000".to_string()],
            jobkorea_codes: vec!["I000".to_string(), "B000".to_string()],
            incruit_codes: vec!["11".to_string(), "18".to_string()],
        }
    }

    /// 3사 코드 벡터가 모두 비어 있는지 여부를 반환합니다.
    ///
    /// - 목적: 부분 매칭만 성공한 경우와 전체 매칭 실패를 구분합니다.
    /// - 입력/인자: `&self` - 지역 코드 묶음 참조
    /// - 반환값: 세 플랫폼 모두 비어 있으면 `true`
    /// - 에러: 없음
    pub fn is_all_empty(&self) -> bool {
        self.saramin_codes.is_empty()
            && self.jobkorea_codes.is_empty()
            && self.incruit_codes.is_empty()
    }
}

/// 파싱된 지역 코드 사전 메모리 캐시.
static LOCATION_CATALOG: OnceLock<LocationCatalog> = OnceLock::new();

/// 내장된 `location_codes.json`을 1회 파싱하여 정적 참조로 반환합니다.
///
/// - 목적: 매 크롤링마다 JSON 파싱 비용을 지불하지 않고 메모리 캐시를 재사용합니다.
/// - 입력/인자: 없음
/// - 반환값: 캐시된 `&'static LocationCatalog`
/// - 에러: 내장 JSON 자산 형식이 손상된 경우 초기화 시 패닉(컴파일 시 포함되는 정적 자산)
fn get_catalog() -> &'static LocationCatalog {
    LOCATION_CATALOG.get_or_init(|| {
        serde_json::from_str(LOCATION_CODES_JSON)
            .expect("내장 location_codes.json 파싱에 실패했습니다")
    })
}

/// 비교용 문자열(공백 제거·소문자 변환)로 정규화합니다.
///
/// - 목적: `"서울 강남구"`와 `"서울강남구"`, `"서울 전체"` 등 공백·대소문자 차이를 흡수합니다.
/// - 입력/인자: `raw` - 원시 지역명 문자열
/// - 반환값: 공백이 제거된 소문자 문자열
/// - 에러: 없음
fn compact_lower(raw: &str) -> String {
    raw.chars()
        .filter(|ch| !ch.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

/// 대상 벡터에 쉼표로 구분된 코드들을 중복 없이 순서대로 추가합니다.
///
/// - 목적: 사람인 `"103000,112000"` 같은 복수 코드 문자열도 안전하게 개별 토큰으로 적재합니다.
/// - 입력/인자: `target` - 누적 대상 벡터, `seen` - 중복 방지 집합, `raw_opt` - 선택적 코드 문자열
/// - 반환값: 없음
/// - 에러: 없음
fn push_unique_codes(
    target: &mut Vec<String>,
    seen: &mut HashSet<String>,
    raw_opt: Option<&str>,
) {
    let Some(raw) = raw_opt else {
        return;
    };
    for part in raw.split(',') {
        let trimmed = part.trim();
        if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
            target.push(trimmed.to_string());
        }
    }
}

/// 사용자 입력 텍스트가 광역 시/도 이름(`"서울"`, `"서울 전체"` 등)과 일치하는지 판별합니다.
///
/// - 목적: 시/도 단독 입력 및 `"~ 전체"` 접미 입력을 일관되게 광역 매칭으로 처리합니다.
/// - 입력/인자: `compact_input` - 공백 제거 소문자 입력, `top_name` - 광역 시/도 이름
/// - 반환값: 일치 시 `true`
/// - 에러: 없음
fn matches_top_region(compact_input: &str, top_name: &str) -> bool {
    let compact_top = compact_lower(top_name);
    if compact_input == compact_top || compact_input == format!("{compact_top}전체") {
        return true;
    }
    if compact_top == "전남광주" {
        return matches!(
            compact_input,
            "전남" | "전남전체" | "광주" | "광주전체" | "전라남도" | "광주광역시"
        );
    }
    false
}

/// 사용자가 설정한 선호 근무 지역 텍스트 배열을 3사 플랫폼별 지역 코드로 변환합니다.
///
/// - 목적: `app_settings.preferred_locations` 값을 사람인(`loc_mcd`), 잡코리아(`condition[local]`), 인크루트(`rgn2`) 코드로 자동 매핑하며,
///   빈 입력이나 매핑 불가가 발생하면 `tracing::warn!` 로깅 후 서울·경기 기본 코드로 안전하게 폴백합니다.
/// - 입력/인자: `preferred_locations` - 사용자가 입력한 선호 근무 지역 문자열 슬라이스
/// - 반환값: 3사 코드가 채워진 `PlatformLocationCodes`
/// - 에러: 없음 (무중단 폴백 보장)
pub fn resolve_locations(preferred_locations: &[String]) -> PlatformLocationCodes {
    let catalog = get_catalog();
    let mut resolved = PlatformLocationCodes::default();
    let mut seen_sm = HashSet::new();
    let mut seen_jk = HashSet::new();
    let mut seen_ic = HashSet::new();

    for raw in preferred_locations {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let compact_input = compact_lower(trimmed);

        // 1단계: 광역 시/도 전체 매칭 ("서울", "서울 전체", "경기" 등)
        let mut matched_top = false;
        for top in &catalog.top_regions {
            if matches_top_region(&compact_input, &top.name) {
                push_unique_codes(&mut resolved.saramin_codes, &mut seen_sm, top.saramin.as_deref());
                push_unique_codes(&mut resolved.jobkorea_codes, &mut seen_jk, top.jobkorea.as_deref());
                push_unique_codes(&mut resolved.incruit_codes, &mut seen_ic, top.incruit.as_deref());
                matched_top = true;
            }
        }
        if matched_top {
            continue;
        }

        // 2단계: 시/군/구 단위 매칭 ("서울 강남구", "강남구", "경기 성남시 분당구" 등)
        for item in &catalog.sub_regions {
            let compact_full = compact_lower(&format!("{}{}", item.parent, item.name));
            let compact_name = compact_lower(&item.name);

            if compact_input == compact_full || compact_input == compact_name {
                push_unique_codes(&mut resolved.saramin_codes, &mut seen_sm, item.saramin.as_deref());
                push_unique_codes(&mut resolved.jobkorea_codes, &mut seen_jk, item.jobkorea.as_deref());
                push_unique_codes(&mut resolved.incruit_codes, &mut seen_ic, item.incruit.as_deref());
            }
        }
    }

    // 3단계: 매핑 결과가 전혀 없거나 특정 플랫폼 코드가 완전히 비어 있으면 서울·경기 기본값으로 안전 폴백
    if resolved.is_all_empty() {
        tracing::warn!(
            input = ?preferred_locations,
            "선호 근무 지역 매핑 결과가 없어 기본 서울·경기 지역 코드로 폴백합니다."
        );
        return PlatformLocationCodes::default_seoul_gyeonggi();
    }

    let defaults = PlatformLocationCodes::default_seoul_gyeonggi();
    if resolved.saramin_codes.is_empty() {
        tracing::warn!(
            input = ?preferred_locations,
            "사람인 지역 코드 매핑이 비어 있어 기본 서울·경기 코드로 보완합니다."
        );
        resolved.saramin_codes = defaults.saramin_codes;
    }
    if resolved.jobkorea_codes.is_empty() {
        tracing::warn!(
            input = ?preferred_locations,
            "잡코리아 지역 코드 매핑이 비어 있어 기본 서울·경기 코드로 보완합니다."
        );
        resolved.jobkorea_codes = defaults.jobkorea_codes;
    }
    if resolved.incruit_codes.is_empty() {
        tracing::warn!(
            input = ?preferred_locations,
            "인크루트 지역 코드 매핑이 비어 있어 기본 서울·경기 코드로 보완합니다."
        );
        resolved.incruit_codes = defaults.incruit_codes;
    }

    resolved
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 정상 시/군/구 입력(`["서울 강남구", "서울 강동구"]`) 시 3사 코드가 정확히 매핑되는지 검증합니다.
    #[test]
    fn test_resolve_locations_exact_sub_regions() {
        let codes = resolve_locations(&[
            "서울 강남구".to_string(),
            "서울 강동구".to_string(),
        ]);

        assert_eq!(codes.saramin_codes, vec!["101010", "101020"]);
        assert_eq!(codes.jobkorea_codes, vec!["I010", "I020"]);
        assert_eq!(codes.incruit_codes, vec!["1111", "1112"]);
        println!(
            "[산출물1] {}",
            serde_json::to_string_pretty(&codes).expect("JSON 직렬화 성공")
        );
    }

    /// 광역 입력(`["서울"]`, `["서울 전체"]`) 시 광역 대표 코드가 정상 도출되는지 검증합니다.
    #[test]
    fn test_resolve_locations_metro_region() {
        let codes1 = resolve_locations(&["서울".to_string()]);
        assert_eq!(codes1.saramin_codes, vec!["101000"]);
        assert_eq!(codes1.jobkorea_codes, vec!["I000"]);
        assert_eq!(codes1.incruit_codes, vec!["11"]);

        let codes2 = resolve_locations(&["서울 전체".to_string()]);
        assert_eq!(codes2, codes1);
    }

    /// 매핑 불가능한 입력이나 빈 입력 시 기본 서울·경기 코드로 안전 폴백되는지 검증합니다.
    #[test]
    fn test_resolve_locations_fallback_on_unknown_or_empty() {
        let unknown = resolve_locations(&["알수없는동네".to_string(), "1234".to_string()]);
        assert_eq!(unknown, PlatformLocationCodes::default_seoul_gyeonggi());

        let alien = resolve_locations(&["외계지역".to_string()]);
        assert_eq!(alien, PlatformLocationCodes::default_seoul_gyeonggi());

        let empty = resolve_locations(&[]);
        assert_eq!(empty, PlatformLocationCodes::default_seoul_gyeonggi());
    }
}
