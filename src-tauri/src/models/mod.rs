//! 백엔드 도메인 엔티티 및 IPC/HTTP 데이터 전송 객체(DTO)를 정의하는 모델 계층 모듈.
//! `job`, `llm_models`, `profile`, `ranking_models`, `session_models`, `settings` 서브모듈을 등록하고 주요 도메인 모델을 재노출합니다.

/// 수집된 채용 공고 및 상태 열거형 모델 모듈.
pub mod job;
/// Gemini API 요청·응답 및 LLM 검색어 증강 IPC DTO 모듈.
pub mod llm_models;
/// 지원 직무 프로필 모델 모듈.
pub mod profile;
/// 다중 쿼리 RRF 랭킹 및 오케스트레이션 요약 DTO 모듈.
pub mod ranking_models;
/// 브라우저 입사지원 세션 연동 및 지원 완료 통지 DTO 모듈.
pub mod session_models;
/// 앱 전역 설정 단일 행 모델 모듈.
pub mod settings;

#[allow(unused_imports)] // Task 03~08 크롤링·서비스·컨트롤러 계층에서 사용 예정
pub use job::{JobPosting, JobStatus};
#[allow(unused_imports)] // Task 06~08 LLM 서비스·프로필 컨트롤러·테스트 계층에서 사용 예정
pub use llm_models::{
    GeminiCandidate, GeminiCandidateContent, GeminiContent, GeminiErrorResponse,
    GeminiGenerationConfig, GeminiPart, GeminiRequest, GeminiResponse, GeminiResponsePart,
    GenerateKeywordsRequest, QueryExpansionResponse,
};
#[allow(unused_imports)] // Task 03~08 프로필·서비스·컨트롤러 계층에서 사용 예정
pub use profile::{CareerFilter, JobProfile, SaveProfileResult};
#[allow(unused_imports)] // Task 05~08 랭킹 서비스·크롤링 오케스트레이터·IPC 계층에서 사용 예정
pub use ranking_models::{CrawlAndRankSummary, QueryCrawlResult, RankedJobCandidate};
#[allow(unused_imports)] // Task 07~08 Axum 세션 컨트롤러·Tauri IPC 계층에서 사용 예정
pub use session_models::{ActiveJobSession, ApplyCompletedRequest, ApplyCompletedResponse};
#[allow(unused_imports)] // Task 05~08 설정·필터·컨트롤러 계층에서 사용 예정
pub use settings::{normalize_linked_social_provider, AppSettings};
