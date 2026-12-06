//! Google Gemini REST API 요청·응답 및 `generate_search_keywords` Tauri IPC 전송 객체(DTO) 모듈.
//!
//! - 목적: Gemini `generateContent` 엔드포인트와의 JSON 직렬화/역직렬화 계약 및 프론트엔드 IPC 요청 스키마를 정의합니다.

use serde::{Deserialize, Serialize};

/// Google Gemini `generateContent` API 요청 최상위 페이로드 DTO.
///
/// - 목적: 프롬프트 콘텐츠 목록과 JSON 응답 강제용 생성 설정(`generationConfig`)을 묶어 전송합니다.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[allow(dead_code)] // Task 06 M2/M3 서비스 및 테스트 연결 전 binary crate clippy -D warnings 허용
pub struct GeminiRequest {
    /// 모델에 전달할 대화·프롬프트 콘텐츠 배열.
    pub contents: Vec<GeminiContent>,
    /// 출력 MIME 타입 및 온도 등 생성 제어 옵션 (`generationConfig` 키로 직렬화).
    #[serde(rename = "generationConfig", skip_serializing_if = "Option::is_none")]
    pub generation_config: Option<GeminiGenerationConfig>,
}

/// Gemini 요청 내 단일 메시지/프롬프트 블록 DTO.
///
/// - 목적: `parts` 배열을 통해 텍스트 프롬프트 조각을 감싸는 표준 요청 구조를 표현합니다.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[allow(dead_code)] // Task 06 M2/M3 서비스 및 테스트 연결 전 binary crate clippy -D warnings 허용
pub struct GeminiContent {
    /// 본문 콘텐츠를 구성하는 텍스트 파트 목록.
    pub parts: Vec<GeminiPart>,
}

/// Gemini 요청 콘텐츠의 개별 텍스트 파트 DTO.
///
/// - 목적: 시스템 지침과 사용자 직무·스택 프롬프트 문자열을 담습니다.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[allow(dead_code)] // Task 06 M2/M3 서비스 및 테스트 연결 전 binary crate clippy -D warnings 허용
pub struct GeminiPart {
    /// 모델에 전달할 원문 프롬프트 텍스트.
    pub text: String,
}

/// Gemini `generateContent` 생성 파라미터 설정 DTO.
///
/// - 목적: 순수 JSON 배열 출력 강제(`application/json`) 및 일관된 키워드 생성을 위한 온도를 지정합니다.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[allow(dead_code)] // Task 06 M2/M3 서비스 및 테스트 연결 전 binary crate clippy -D warnings 허용
pub struct GeminiGenerationConfig {
    /// 응답 본문 MIME 타입 (예: `"application/json"`).
    pub response_mime_type: String,
    /// 샘플링 온도 (0.2~0.4 권장, 미지정 시 직렬화에서 생략).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
}

/// Google Gemini `generateContent` API 응답 최상위 DTO.
///
/// - 목적: 정상 응답의 `candidates` 목록 또는 API 오류 시 반환되는 `error` 객체를 안전하게 역직렬화합니다.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[allow(dead_code)] // Task 06 M2/M3 서비스 및 테스트 연결 전 binary crate clippy -D warnings 허용
pub struct GeminiResponse {
    /// 생성된 후보 응답 목록 (오류 응답 시 `None`일 수 있음).
    pub candidates: Option<Vec<GeminiCandidate>>,
    /// Gemini REST API가 반환한 구조화된 오류 객체 (정상 응답 시 `None`).
    pub error: Option<GeminiErrorResponse>,
}

/// Gemini 응답의 단일 생성 후보 DTO.
///
/// - 목적: 각 후보가 포함한 `content` 블록을 감쌉니다.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[allow(dead_code)] // Task 06 M2/M3 서비스 및 테스트 연결 전 binary crate clippy -D warnings 허용
pub struct GeminiCandidate {
    /// 후보 응답의 콘텐츠 본문 컨테이너.
    pub content: GeminiCandidateContent,
}

/// Gemini 응답 후보 내부의 콘텐츠 파트 목록 DTO.
///
/// - 목적: 모델이 출력한 텍스트 파트 배열(`parts`)을 보관합니다.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[allow(dead_code)] // Task 06 M2/M3 서비스 및 테스트 연결 전 binary crate clippy -D warnings 허용
pub struct GeminiCandidateContent {
    /// 모델 응답을 구성하는 텍스트 파트 목록.
    pub parts: Vec<GeminiResponsePart>,
}

/// Gemini 응답 콘텐츠의 개별 텍스트 파트 DTO.
///
/// - 목적: JSON 문자열 배열(또는 마크다운 코드블록 래핑 문자열)이 담긴 `text` 필드를 추출합니다.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[allow(dead_code)] // Task 06 M2/M3 서비스 및 테스트 연결 전 binary crate clippy -D warnings 허용
pub struct GeminiResponsePart {
    /// 모델이 생성한 원시 응답 텍스트.
    pub text: String,
}

/// Gemini REST API 오류 응답 내부 상세 DTO.
///
/// - 목적: HTTP 상태 코드 외에 본문 `error` 객체의 코드·메시지·상태 문자열을 진단 및 에러 매핑에 활용합니다.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[allow(dead_code)] // Task 06 M2/M3 서비스 및 테스트 연결 전 binary crate clippy -D warnings 허용
pub struct GeminiErrorResponse {
    /// Google API 표준 정수 오류 코드 (예: `401`, `403`, `429`).
    pub code: i32,
    /// Gemini 서버가 전달한 오류 상세 설명 메시지.
    pub message: String,
    /// gRPC/HTTP 스타일 상태 식별 문자열 (예: `"UNAUTHENTICATED"`, `"RESOURCE_EXHAUSTED"`).
    pub status: String,
}

/// Tauri IPC `generate_search_keywords` 커맨드 요청 페이로드 DTO.
///
/// - 목적: 프론트엔드에서 사용자의 목표 직무명과 주력 기술 스택을 전달받아 LLM 검색어 증강을 요청합니다.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[allow(dead_code)] // Task 06 M2/M3 컨트롤러·서비스 연결 전 binary crate clippy -D warnings 허용
pub struct GenerateKeywordsRequest {
    /// 사용자의 목표 직무명 (예: `"백엔드 개발자"`).
    pub profile_name: String,
    /// 사용자의 주력 기술 스택 태그 목록 (예: `["Rust", "PostgreSQL"]`).
    pub tech_tags: Vec<String>,
}

/// Gemini 직무 분석 및 확장 응답 DTO (`QueryExpansionResponse`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct QueryExpansionResponse {
    /// 분석 대상 직무명.
    pub job_title: String,
    /// 직무명 기반 추천 검색 쿼리 목록.
    #[serde(default)]
    pub queries: Vec<String>,
    /// 해당 직무가 기술 스택/툴 필터링을 필요로 하는지 여부.
    pub requires_tech_stack: bool,
    /// 직무 특성에 맞춰 추천된 기피어 목록 (5~7개).
    #[serde(default)]
    pub recommended_blacklists: Vec<String>,
    /// 판별 사유 요약.
    #[serde(default)]
    pub reason: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `GeminiRequest`가 `"generationConfig"`, `"response_mime_type": "application/json"`, `"temperature"` 규칙대로 직렬화되는지 검증합니다.
    ///
    /// - 목적: Gemini REST API가 요구하는 카멜케이스(`generationConfig`) 및 스네이크케이스(`response_mime_type`) 필드명 규약을 보장합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 직렬화 또는 단언 실패 시 패닉
    #[test]
    fn test_gemini_request_serialization_format() {
        let req = GeminiRequest {
            contents: vec![GeminiContent {
                parts: vec![GeminiPart {
                    text: "Target Job Title: Rust 백엔드 개발자".to_string(),
                }],
            }],
            generation_config: Some(GeminiGenerationConfig {
                response_mime_type: "application/json".to_string(),
                temperature: Some(0.3),
            }),
        };

        let json = serde_json::to_value(&req).expect("GeminiRequest 직렬화에 성공해야 합니다");
        assert_eq!(
            json["contents"][0]["parts"][0]["text"],
            "Target Job Title: Rust 백엔드 개발자"
        );
        assert_eq!(
            json["generationConfig"]["response_mime_type"],
            "application/json"
        );
        let temp = json["generationConfig"]["temperature"]
            .as_f64()
            .expect("temperature는 숫자여야 합니다");
        assert!((temp - 0.3).abs() < 1e-6);
        assert!(json.get("generation_config").is_none());

        // 선택 필드(generationConfig / temperature)가 None이면 JSON에서 생략되어야 합니다.
        let minimal_req = GeminiRequest {
            contents: vec![GeminiContent {
                parts: vec![GeminiPart {
                    text: "ping".to_string(),
                }],
            }],
            generation_config: None,
        };
        let minimal_json =
            serde_json::to_value(&minimal_req).expect("최소 GeminiRequest 직렬화에 성공해야 합니다");
        assert!(minimal_json.get("generationConfig").is_none());
    }

    /// `GeminiResponse`가 정상 `candidates` 페이로드와 오류 `error` 페이로드를 모두 올바르게 역직렬화하는지 검증합니다.
    ///
    /// - 목적: Gemini API 정상 응답과 에러 응답 JSON 구조에 대한 역직렬화 계약을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 역직렬화 또는 단언 실패 시 패닉
    #[test]
    fn test_gemini_response_deserializes_candidates_and_error_payloads() {
        let success_payload = r#"{
            "candidates": [
                {
                    "content": {
                        "parts": [
                            { "text": "[\"백엔드\", \"서버 개발\", \"Backend\", \"Rust\"]" }
                        ]
                    }
                }
            ]
        }"#;

        let ok_resp: GeminiResponse = serde_json::from_str(success_payload)
            .expect("정상 GeminiResponse 역직렬화에 성공해야 합니다");
        assert!(ok_resp.error.is_none());
        let candidates = ok_resp.candidates.expect("candidates가 존재해야 합니다");
        assert_eq!(candidates.len(), 1);
        assert_eq!(
            candidates[0].content.parts[0].text,
            r#"["백엔드", "서버 개발", "Backend", "Rust"]"#
        );

        let error_payload = r#"{
            "error": {
                "code": 429,
                "message": "Quota exceeded for quota metric.",
                "status": "RESOURCE_EXHAUSTED"
            }
        }"#;

        let err_resp: GeminiResponse = serde_json::from_str(error_payload)
            .expect("오류 GeminiResponse 역직렬화에 성공해야 합니다");
        assert!(err_resp.candidates.is_none());
        let err = err_resp.error.expect("error 객체가 존재해야 합니다");
        assert_eq!(err.code, 429);
        assert_eq!(err.status, "RESOURCE_EXHAUSTED");
        assert_eq!(err.message, "Quota exceeded for quota metric.");
    }

    /// `GenerateKeywordsRequest`가 JSON 문자열로부터 올바르게 역직렬화되는지 검증합니다.
    ///
    /// - 목적: Tauri IPC 경계에서 전달되는 `profile_name` 및 `tech_tags` 페이로드 파싱을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 역직렬화 또는 단언 실패 시 패닉
    #[test]
    fn test_generate_keywords_request_deserialization() {
        let raw_json = r#"{
            "profile_name": "백엔드 개발자",
            "tech_tags": ["Rust", "Axum", "PostgreSQL"]
        }"#;

        let req: GenerateKeywordsRequest = serde_json::from_str(raw_json)
            .expect("GenerateKeywordsRequest 역직렬화에 성공해야 합니다");
        assert_eq!(req.profile_name, "백엔드 개발자");
        assert_eq!(req.tech_tags, vec!["Rust", "Axum", "PostgreSQL"]);
    }
}
