//! 브라우저 입사지원 세션 연동 및 지원 완료 통지를 위한 Axum HTTP DTO 모델 모듈.

use serde::{Deserialize, Serialize};

/// 현재 브라우저 지원 세션에 연동된 활성 채용 공고 DTO.
///
/// - 목적: 데스크톱 앱에서 선택한 공고와 매칭 이력서 제목을 로컬 Axum API(`GET /api/active-job`)를 통해 유저스크립트에 전달합니다.
/// - 주의: 세션이 없을 때도 모든 선택적 필드가 JSON `null`로 명시 직렬화되도록 `skip_serializing_if`를 사용하지 않습니다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveJobSession {
    /// 활성화된 지원 대상 공고 존재 여부(`true`: 활성, `false`: 없음).
    pub has_active_job: bool,
    /// SQLite `job_postings.id` 기본 키.
    pub job_id: Option<i64>,
    /// 채용 플랫폼 식별자(`"SARAMIN"`, `"JOBKOREA"`, `"INCRUIT"`).
    pub platform: Option<String>,
    /// 플랫폼 내 고유 공고 식별자.
    pub external_id: Option<String>,
    /// 채용 기업명.
    pub company_name: Option<String>,
    /// 해당 공고에 매칭된 이력서 제목(브라우저 자동 선택 대상).
    pub target_resume_title: Option<String>,
    /// 직무 프로필에 연결된 포트폴리오 URL.
    pub portfolio_url: Option<String>,
}

impl ActiveJobSession {
    /// 활성 세션이 없을 때 반환하는 빈 세션 DTO를 생성합니다.
    ///
    /// - 목적: `has_active_job: false` 및 모든 선택적 필드가 `None`(`null`)인 일관된 기본 응답을 제공합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 모든 선택적 필드가 `None`으로 초기화된 `ActiveJobSession`
    /// - 에러: 없음
    pub fn empty() -> Self {
        Self {
            has_active_job: false,
            job_id: None,
            platform: None,
            external_id: None,
            company_name: None,
            target_resume_title: None,
            portfolio_url: None,
        }
    }
}

impl Default for ActiveJobSession {
    /// 기본 `ActiveJobSession` 인스턴스(비어 있는 비활성 세션)를 반환합니다.
    ///
    /// - 목적: `ActiveJobSession::empty()`에 위임하여 `Default` 트레이트 계약을 충족합니다.
    /// - 입력/인자: 없음
    /// - 반환값: `ActiveJobSession::empty()` 결과
    /// - 에러: 없음
    fn default() -> Self {
        Self::empty()
    }
}

/// 브라우저 유저스크립트에서 지원 완료 시 전송하는 요청 페이로드 DTO.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplyCompletedRequest {
    /// SQLite `job_postings.id` 기본 키.
    pub job_id: i64,
    /// 채용 플랫폼 식별자(`"SARAMIN"`, `"JOBKOREA"`, `"INCRUIT"`).
    pub platform: String,
    /// 플랫폼 내 고유 공고 식별자.
    pub external_id: String,
}

/// 지원 완료 처리 결과 응답 DTO.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplyCompletedResponse {
    /// 지원 완료 DB 반영 및 세션 정리 성공 여부.
    pub success: bool,
    /// 사용자 및 유저스크립트 로깅용 한글 처리 결과 메시지.
    pub message: String,
    /// SQLite `job_postings.applied_at`에 기록된 지원 완료 시각 문자열.
    pub applied_at: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ActiveJobSession::empty()` 및 `Default`가 `has_active_job: false`와 모든 `null` 필드를 명시적으로 직렬화하는지 검증합니다.
    ///
    /// - 목적: `skip_serializing_if` 미사용 원칙에 따라 JSON 응답에서 7개 키가 모두 보존됨을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 직렬화 또는 단언 실패 시 패닉
    #[test]
    fn test_active_job_session_empty_serializes_explicit_null_fields() {
        let empty = ActiveJobSession::empty();
        assert_eq!(empty, ActiveJobSession::default());
        assert!(!empty.has_active_job);

        let json_str = serde_json::to_string(&empty)
            .expect("ActiveJobSession::empty() 직렬화에 성공해야 합니다");
        assert_eq!(
            json_str,
            r#"{"has_active_job":false,"job_id":null,"platform":null,"external_id":null,"company_name":null,"target_resume_title":null,"portfolio_url":null}"#
        );
    }

    /// `ApplyCompletedRequest`와 `ApplyCompletedResponse`의 JSON 직렬화·역직렬화 왕복을 검증합니다.
    ///
    /// - 목적: HTTP 요청/응답 DTO 필드명과 타입이 명세와 정확히 일치함을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 직렬화/역직렬화 또는 단언 실패 시 패닉
    #[test]
    fn test_apply_completed_dtos_serde_roundtrip() {
        let req = ApplyCompletedRequest {
            job_id: 42,
            platform: "SARAMIN".to_string(),
            external_id: "55706180".to_string(),
        };
        let req_json = serde_json::to_string(&req).expect("요청 DTO 직렬화 성공");
        let parsed_req: ApplyCompletedRequest =
            serde_json::from_str(&req_json).expect("요청 DTO 역직렬화 성공");
        assert_eq!(parsed_req, req);

        let resp = ApplyCompletedResponse {
            success: true,
            message: "지원 완료 상태가 반영되었습니다.".to_string(),
            applied_at: "2026-12-03 19:30:00".to_string(),
        };
        let resp_json = serde_json::to_string(&resp).expect("응답 DTO 직렬화 성공");
        let parsed_resp: ApplyCompletedResponse =
            serde_json::from_str(&resp_json).expect("응답 DTO 역직렬화 성공");
        assert_eq!(parsed_resp, resp);
    }
}
