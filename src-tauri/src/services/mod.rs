//! 도메인 비즈니스 로직 및 워크플로 조율을 담당하는 서비스 계층 모듈.
//! Task 02~08에서 프로필, 공고 수집, AI 분석, 지원 관리 서비스가 본 모듈 하위에 등록됩니다.

/// 수집·필터링·RRF 랭킹·상세 보강·DB Upsert 파이프라인 오케스트레이션 서비스 모듈.
pub mod crawl_service;
/// 1차 하드 룰(블랙리스트 키워드, 경력 초과·시니어 정규식, 빈 항목 방어) 필터링 서비스 모듈.
pub mod filter_service;
/// Google Gemini REST API 연동 LLM 다중 검색어 증강 서비스 모듈.
pub mod llm_service;
/// 다중 검색어 RRF(k=60) 앙상블 랭킹 및 매칭 점수(0~100) 산출 서비스 모듈.
pub mod ranking_service;
/// 브라우저 입사지원 연동을 위한 인메모리 활성 공고 세션 관리 서비스 모듈.
pub mod session_service;

#[allow(unused_imports)] // Task 08 Tauri IPC 커맨드 연결 전 바이너리 크레이트 미참조 경로 허용
pub use crawl_service::CrawlService;
#[allow(unused_imports)] // 서비스·컨트롤러 계층 외부 재사용 경로 허용
pub use filter_service::FilterService;
#[allow(unused_imports)] // Task 06 M3 프로필 컨트롤러 및 상태 등록 전 바이너리 크레이트 미참조 경로 허용
pub use llm_service::{LlmConfig, LlmService};
#[allow(unused_imports)] // 서비스·컨트롤러 계층 외부 재사용 경로 허용
pub use ranking_service::RankingService;
#[allow(unused_imports)] // Task 07~08 Axum 세션 컨트롤러 및 Tauri IPC 상태 등록에서 사용
pub use session_service::SessionService;
