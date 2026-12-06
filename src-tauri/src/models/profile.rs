//! 지원 직무 프로필(`job_profiles`) 도메인 엔티티 및 DTO를 정의하는 모델 모듈.

use serde::{Deserialize, Serialize};

/// 지원 직무 프로필별 통합 경력 조건 필터 구조체.
///
/// - 목적: 최소~최대 경력 연차 범위와 신입/경력무관 포함 여부를 저장하여 사람인·잡코리아 크롤러 쿼리로 변환합니다.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct CareerFilter {
    /// 최소 경력 연차 (`0`: 신입, `1`~`20`: 연차).
    pub career_min: u8,
    /// 최대 경력 연차 (`1`~`20`, `None`이면 제한 없음).
    pub career_max: Option<u8>,
    /// 신입 공고 포함 여부 (기본값: `true`).
    pub include_newbie: bool,
    /// 경력무관 공고 포함 여부 (기본값: `true`).
    pub include_irrelevant: bool,
}

impl Default for CareerFilter {
    fn default() -> Self {
        Self {
            career_min: 0,
            career_max: None,
            include_newbie: true,
            include_irrelevant: true,
        }
    }
}

/// 사용자 지원 직무별 이력서 매칭, 기술 태그 및 검색 키워드를 보관하는 프로필 엔티티.
///
/// - 목적: SQLite `job_profiles` 테이블 행과 Rust 도메인 객체 간의 직렬화/역직렬화 매핑을 제공합니다.
/// - 입력/인자: 각 필드는 `job_profiles` 테이블 컬럼과 1:1로 대응됩니다.
/// - 반환값: 해당 없음(데이터 모델 구조체)
/// - 에러: 해당 없음
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[allow(dead_code)] // Task 03~08 프로필 CRUD 및 서비스 계층에서 사용 예정
pub struct JobProfile {
    /// SQLite 자동 증가 기본 키(신규 생성 시 `None`, 저장 후 `Some(id)`).
    pub id: Option<i64>,
    /// 사용자가 지정한 직무 프로필 표시 이름(예: `"백엔드 Rust 개발자"`).
    pub profile_name: String,
    /// 포트폴리오 또는 GitHub/개인 홈페이지 URL.
    pub portfolio_url: String,
    /// 핵심 보유 기술 태그 목록(SQLite `tech_tags` 컬럼에 JSON 배열 문자열로 저장, 기본값 `'[]'`).
    pub tech_tags: Vec<String>,
    /// 채용 플랫폼 검색에 사용할 키워드 목록(SQLite `search_keywords` 컬럼에 JSON 배열 문자열로 저장, 기본값 `'[]'`).
    pub search_keywords: Vec<String>,
    /// 프로필별 1차 하드 룰 필터링 기피 키워드 목록(SQLite `blacklist_keywords` 컬럼에 JSON 배열 문자열로 저장, 기본값 `'[]'`).
    #[serde(default)]
    pub blacklist_keywords: Vec<String>,
    /// 사람인 자동 지원 시 매칭할 이력서 제목(선택 사항).
    pub saramin_resume_title: Option<String>,
    /// 잡코리아 자동 지원 시 매칭할 이력서 제목(선택 사항).
    pub jobkorea_resume_title: Option<String>,
    /// 인크루트 자동 지원 시 매칭할 이력서 제목(선택 사항).
    pub incruit_resume_title: Option<String>,
    /// 프로필별 통합 경력 조건 필터(최소/최대 연차, 신입/경력무관 포함 여부).
    #[serde(default)]
    pub career_filter: CareerFilter,
    /// 직무명 기반 Gemini/휴리스틱 판별 결과 기술스택/툴 입력 필요 여부.
    #[serde(default)]
    pub requires_tech_stack: bool,
    /// 프로필 활성화 여부(SQLite `is_active` INTEGER `0`/`1`과 매핑).
    pub is_active: bool,
    /// 레코드 최초 생성 시각(SQLite `CURRENT_TIMESTAMP` 문자열, 신규 생성 시 `None`).
    pub created_at: Option<String>,
    /// 레코드 마지막 수정 시각(SQLite `CURRENT_TIMESTAMP` 문자열, 신규 생성 시 `None`).
    pub updated_at: Option<String>,
}

/// `save_profile` IPC 커맨드가 프로필 저장 및 직무 분석 결과를 함께 반환할 때 사용하는 응답 DTO.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SaveProfileResult {
    /// 저장된 최신 직무 프로필 엔티티.
    pub profile: JobProfile,
    /// Gemini(또는 폴백)가 분석한 직무 확장·기술스택 필요 여부·맞춤 기피어 추천 결과.
    pub expansion: crate::models::QueryExpansionResponse,
}
