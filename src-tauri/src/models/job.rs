//! 수집된 채용 공고(`job_postings`) 엔티티와 지원 상태(`JobStatus`) 열거형을 정의하는 모델 모듈.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// 채용 공고의 사용자 열람 및 지원 진행 상태를 나타내는 열거형.
///
/// - 목적: `job_postings.status` 컬럼의 허용 상태값(`'NEW'`, `'VIEWED'`, `'APPLIED'`, `'PASS'`)을 컴파일 타임에 보장합니다.
/// - 입력/인자: 각 변형은 DB 문자열 표현과 1:1로 대응됩니다.
/// - 반환값: 해당 없음(상태 열거형)
/// - 에러: 해당 없음
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[allow(clippy::upper_case_acronyms)] // TASK_SPEC.md 및 DB 문자열 규격('NEW', 'VIEWED', 'APPLIED', 'PASS')과 일치 유지
#[allow(dead_code)] // Task 03~08 공고 수집·랭킹·지원 상태 추적에서 사용 예정
pub enum JobStatus {
    /// 신규 수집되어 아직 확인하지 않은 상태(`"NEW"`).
    NEW,
    /// 상세 공고를 열람한 상태(`"VIEWED"`).
    VIEWED,
    /// 지원 완료된 상태(`"APPLIED"` - 재수집 Upsert 시 덮어쓰기 보호 대상).
    APPLIED,
    /// 관심 없음/제외 처리한 상태(`"PASS"`).
    PASS,
}

#[allow(dead_code)] // Task 02~08 리포지토리 바인딩 및 상태 직렬화에서 사용 예정
impl JobStatus {
    /// `JobStatus` 열거형 변형을 DB 저장 및 비교용 대문자 문자열 슬라이스로 반환합니다.
    ///
    /// - 목적: SQL 바인딩과 로깅 시 힙 할당 없이 정규화된 상태 문자열을 제공합니다.
    /// - 입력/인자: `&self` - 공고 상태 열거형 참조
    /// - 반환값: `"NEW"`, `"VIEWED"`, `"APPLIED"`, `"PASS"` 중 하나의 정적 문자열 슬라이스
    /// - 에러: 없음
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::NEW => "NEW",
            Self::VIEWED => "VIEWED",
            Self::APPLIED => "APPLIED",
            Self::PASS => "PASS",
        }
    }
}

impl fmt::Display for JobStatus {
    /// `JobStatus`를 대문자 상태 문자열로 포맷팅합니다.
    ///
    /// - 목적: `Display` 구현을 통해 `to_string()` 및 문자열 보간(`format!`)을 Clippy 경고 없이 지원합니다.
    /// - 입력/인자: `f` - 포맷 출력 버퍼
    /// - 반환값: 포맷 성공 시 `Ok(())`
    /// - 에러: 버퍼 쓰기 실패 시 `std::fmt::Error`
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for JobStatus {
    type Err = String;

    /// 문자열을 `JobStatus` 열거형으로 파싱합니다.
    ///
    /// - 목적: SQLite `status` 컬럼 또는 외부 입력 문자열을 타입 안전한 `JobStatus`로 역직렬화합니다.
    /// - 입력/인자: `s` - 파싱할 상태 문자열(대문자 정확 일치만 허용)
    /// - 반환값: 유효한 경우 `Ok(JobStatus)`
    /// - 에러: 허용되지 않은 상태 문자열인 경우 원인 설명이 담긴 `Err(String)` 반환
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "NEW" => Ok(Self::NEW),
            "VIEWED" => Ok(Self::VIEWED),
            "APPLIED" => Ok(Self::APPLIED),
            "PASS" => Ok(Self::PASS),
            other => Err(format!(
                "유효하지 않은 공고 상태값입니다: '{other}' (허용값: NEW, VIEWED, APPLIED, PASS)"
            )),
        }
    }
}

/// 채용 플랫폼에서 수집되어 RRF 앙상블 점수 및 지원 상태를 함께 추적하는 공고 엔티티.
///
/// - 목적: SQLite `job_postings` 테이블과 Rust 서비스/크롤러/리포지토리 계층 간의 표준 데이터 모델을 제공합니다.
/// - 입력/인자: 각 필드는 `job_postings` 컬럼 정의와 대응됩니다.
/// - 반환값: 해당 없음(데이터 모델 구조체)
/// - 에러: 해당 없음
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[allow(dead_code)] // Task 03~08 크롤링·랭킹·세션 연동 계층에서 사용 예정
pub struct JobPosting {
    /// SQLite 자동 증가 기본 키(신규 생성/Upsert 요청 시 `None`, 조회 시 `Some(id)`).
    pub id: Option<i64>,
    /// 수집 출처 플랫폼 식별자(`"SARAMIN"`, `"JOBKOREA"`, `"INCRUIT"`).
    pub platform: String,
    /// 플랫폼 내 고유 공고 식별자(`(platform, external_id)` 복합 UNIQUE 키 구성).
    pub external_id: String,
    /// 공고가 매칭된 지원 직무 프로필 외래 키(`job_profiles.id`, 프로필 삭제 시 `NULL`).
    pub profile_id: Option<i64>,
    /// 채용 기업명.
    pub company_name: String,
    /// 공고 제목.
    pub title: String,
    /// 공고 상세 페이지 URL.
    pub detail_url: String,
    /// 접수 마감일 문자열(상시채용 등 미상 시 `None`).
    pub deadline: Option<String>,
    /// 현재 파악된 지원자 수(기본값 `0`).
    pub applicants_count: i32,
    /// 원격근무 유형 코드(`0`: 일반출근, `1`: 하이브리드, `2`: 풀재택).
    pub is_remote: i32,
    /// 근무 지역 문자열(선택 사항).
    pub location: Option<String>,
    /// 공고에서 추출된 기술 태그 목록(SQLite `tech_tags` 컬럼에 JSON 배열 문자열로 저장, `NULL` 허용 시 빈 벡터로 복원).
    pub tech_tags: Vec<String>,
    /// RRF(Reciprocal Rank Fusion) 앙상블 랭킹 점수.
    pub rrf_score: f64,
    /// 프로필 기술/조건 기반 매칭 점수(0~100 정수 등).
    pub match_score: i32,
    /// 현재 공고 열람/지원 상태(`NEW`, `VIEWED`, `APPLIED`, `PASS`).
    pub status: JobStatus,
    /// 지원 완료 일시 문자열(미지원 상태일 경우 `None`).
    pub applied_at: Option<String>,
    /// 레코드 최초 생성 시각(SQLite `CURRENT_TIMESTAMP` 문자열).
    pub created_at: Option<String>,
    /// 레코드 마지막 수정 시각(SQLite `CURRENT_TIMESTAMP` 문자열).
    pub updated_at: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `JobStatus`의 `Display` 및 `FromStr` 왕복 변환과 비정상 입력 거부를 검증합니다.
    ///
    /// - 목적: DB 저장 문자열과 Rust 열거형 간 양방향 변환이 무결하며 잘못된 상태 토큰을 정확히 거부함을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_job_status_display_and_from_str_round_trip() {
        let cases = [
            (JobStatus::NEW, "NEW"),
            (JobStatus::VIEWED, "VIEWED"),
            (JobStatus::APPLIED, "APPLIED"),
            (JobStatus::PASS, "PASS"),
        ];

        for (status, expected_str) in cases {
            assert_eq!(status.as_str(), expected_str);
            assert_eq!(status.to_string(), expected_str);

            let parsed = JobStatus::from_str(expected_str)
                .expect("유효한 대문자 JobStatus 문자열은 파싱에 성공해야 합니다");
            assert_eq!(parsed, status);
        }

        // 소문자, 공백, 미정의 문자열은 거부되어야 합니다.
        for invalid in ["", "new", "applied", "UNKNOWN", " APPLIED ", "DELETED"] {
            let err = JobStatus::from_str(invalid)
                .expect_err("허용되지 않은 상태 문자열은 실패해야 합니다");
            assert!(
                err.contains("유효하지 않은 공고 상태값"),
                "에러 메시지에 안내 문구가 포함되어야 합니다: {err}"
            );
        }
    }
}
