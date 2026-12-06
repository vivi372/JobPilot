//! 앱 전역 설정(`app_settings`) 단일 행 엔티티 및 DTO를 정의하는 모델 모듈.

use serde::{Deserialize, Serialize};

/// Gemini API 키, 블랙리스트 필터 키워드 및 선호 근무 지역을 저장하는 전역 설정 엔티티.
///
/// - 목적: SQLite `app_settings` 테이블의 단일 행(`id = 1`)을 Rust 구조체로 매핑합니다.
/// - 입력/인자: 각 필드는 `app_settings` 테이블 컬럼과 1:1로 대응됩니다.
/// - 반환값: 해당 없음(데이터 모델 구조체)
/// - 에러: 해당 없음
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[allow(dead_code)] // Task 05~08 필터링·LLM·전역 설정 계층에서 사용 예정
pub struct AppSettings {
    /// 단일 행 보장을 위한 고정 기본 키(항상 `1`, DB `CHECK (id = 1)` 제약 적용).
    pub id: i64,
    /// Gemini LLM 분석/추천 연동용 사용자 API 키(미설정 시 `None`).
    pub gemini_api_key: Option<String>,
    /// 공고 수집 시 자동 제외할 블랙리스트 키워드 목록(DB: JSON TEXT).
    pub blacklist_keywords: Vec<String>,
    /// 전역 보유 기술 스택 및 활용 툴 풀(DB: JSON TEXT).
    #[serde(default)]
    pub global_skills: Vec<String>,
    /// 사용자가 선호하는 근무 지역 목록(DB: JSON TEXT).
    pub preferred_locations: Vec<String>,
    /// 세션 유지 및 소셜 자동 재인증에 연동된 소셜 계정 제공자(`"NONE"` | `"KAKAO"` | `"NAVER"`).
    #[serde(default = "default_linked_social_provider")]
    pub linked_social_provider: String,
    /// 설정 마지막 수정 시각(SQLite `CURRENT_TIMESTAMP` 문자열).
    pub updated_at: Option<String>,
}

/// 연동된 소셜 계정 제공자 기본값(`"NONE"`)을 반환합니다.
pub fn default_linked_social_provider() -> String {
    "NONE".to_string()
}

/// 소셜 계정 제공자 문자열을 `"NONE"`, `"KAKAO"`, `"NAVER"` 중 하나로 정규화합니다.
pub fn normalize_linked_social_provider(raw: &str) -> String {
    match raw.trim().to_ascii_uppercase().as_str() {
        "KAKAO" => "KAKAO".to_string(),
        "NAVER" => "NAVER".to_string(),
        _ => "NONE".to_string(),
    }
}
