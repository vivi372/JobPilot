//! 백엔드 도메인 엔티티 및 IPC/HTTP 데이터 전송 객체(DTO)를 정의하는 모델 계층 모듈.
//! `job`, `profile`, `settings` 서브모듈을 등록하고 주요 도메인 모델을 재노출합니다.

/// 수집된 채용 공고 및 상태 열거형 모델 모듈.
pub mod job;
/// 지원 직무 프로필 모델 모듈.
pub mod profile;
/// 앱 전역 설정 단일 행 모델 모듈.
pub mod settings;

#[allow(unused_imports)] // Task 03~08 크롤링·서비스·컨트롤러 계층에서 사용 예정
pub use job::{JobPosting, JobStatus};
#[allow(unused_imports)] // Task 03~08 프로필·서비스·컨트롤러 계층에서 사용 예정
pub use profile::JobProfile;
#[allow(unused_imports)] // Task 05~08 설정·필터·컨트롤러 계층에서 사용 예정
pub use settings::AppSettings;
