//! JobPilot Tauri v2 백엔드 애플리케이션 진입점 및 7대 계층 모듈 루트 선언.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// IPC 및 HTTP 라우팅을 담당하는 컨트롤러 계층.
pub mod controllers;
/// 비즈니스 로직 및 도메인 흐름을 담당하는 서비스 계층.
pub mod services;
/// 채용 공고 수집 및 파싱을 담당하는 크롤러 계층.
pub mod crawlers;
/// SQLite 영속화 및 CRUD를 담당하는 리포지토리 계층.
pub mod repositories;
/// 도메인 엔티티 및 DTO를 정의하는 모델 계층.
pub mod models;
/// 순수 도메인 보조 함수를 제공하는 헬퍼 계층.
pub mod helpers;
/// 공통 에러 빌더 및 분산 추적 로깅 유틸리티 계층.
pub mod utils;

/// JobPilot Tauri 애플리케이션의 로깅 인프라를 초기화하고 데스크톱 런타임을 실행합니다.
///
/// - 목적: 전역 `tracing` 로거 초기화, 시작 배너 로깅, Tauri 플러그인 및 IPC 커맨드 핸들러 등록 후 이벤트 루프를 시작합니다.
/// - 입력/인자: 없음
/// - 반환값: 없음 (`()` 반환)
/// - 에러: Tauri 런타임 초기화 또는 이벤트 루프 실행 실패 시 명확한 한글 메시지와 함께 패닉이 발생합니다.
fn main() {
    utils::trace_util::init_tracing();

    let startup_trace_id = utils::trace_util::generate_trace_id();
    let startup_span = utils::trace_util::create_request_span(&startup_trace_id);
    let _startup_guard = startup_span.enter();
    tracing::info!("JobPilot 백엔드 애플리케이션을 시작합니다.");

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![controllers::health_check])
        .run(tauri::generate_context!())
        .expect("JobPilot Tauri 애플리케이션 실행 중 오류가 발생했습니다");
}
