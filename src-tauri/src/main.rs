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
/// Tauri v2 인앱 웹뷰(공고 지원 및 소셜 사전 인증) 관리 계층.
pub mod webview;

use tauri::{Listener, Manager};

/// JobPilot Tauri 애플리케이션의 로깅 인프라 및 SQLite 데이터베이스를 초기화하고 데스크톱 런타임을 실행합니다.
///
/// - 목적: 전역 `tracing` 로거 초기화, 시작 배너 로깅, 앱 데이터 디렉터리 내 SQLite 연결 풀(`DbPool`) 초기화 및 Tauri 상태 등록 후 이벤트 루프를 시작합니다.
/// - 입력/인자: 없음
/// - 반환값: 없음 (`()` 반환)
/// - 에러: Tauri 런타임 초기화, SQLite 마이그레이션 또는 이벤트 루프 실행 실패 시 명확한 한글 메시지와 함께 패닉이 발생합니다.
fn main() {
    utils::trace_util::init_tracing();

    let startup_trace_id = utils::trace_util::generate_trace_id();
    let startup_span = utils::trace_util::create_request_span(&startup_trace_id);
    let _startup_guard = startup_span.enter();
    tracing::info!("JobPilot 백엔드 애플리케이션을 시작합니다.");

    let setup_trace_id = startup_trace_id.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            // Tauri 앱 데이터 디렉터리 하위에 영속 SQLite 파일(jobpilot.db)을 열고 DDL을 초기화합니다.
            let app_data_dir = app.path().app_data_dir().map_err(|err| {
                tracing::error!(
                    trace_id = %setup_trace_id,
                    error = %err,
                    "애플리케이션 데이터 디렉터리 경로 조회에 실패했습니다."
                );
                Box::<dyn std::error::Error>::from(format!(
                    "애플리케이션 데이터 디렉터리 경로 조회에 실패했습니다: {err}"
                ))
            })?;
            let db_path = app_data_dir.join("jobpilot.db");

            let db_pool = repositories::open_pool(&db_path, &setup_trace_id).map_err(|err| {
                tracing::error!(
                    trace_id = %setup_trace_id,
                    error = %err,
                    "SQLite 데이터베이스 초기화에 실패했습니다."
                );
                Box::<dyn std::error::Error>::from(err)
            })?;

            let db_pool_for_service = db_pool.clone();
            let db_pool_for_axum = db_pool.clone();
            let db_pool_for_webview_event = db_pool.clone();
            app.manage(db_pool);

            // 네트워크 호출 없이 공고 수집·필터·RRF 랭킹 오케스트레이션 서비스를 초기화해 Tauri 상태에 등록합니다.
            let crawl_service = services::CrawlService::new(db_pool_for_service).map_err(|err| {
                tracing::error!(
                    trace_id = %setup_trace_id,
                    error = %err,
                    "크롤링 및 랭킹 오케스트레이션 서비스 초기화에 실패했습니다."
                );
                Box::<dyn std::error::Error>::from(err)
            })?;
            app.manage(crawl_service);

            // Gemini REST API 연동 LLM 다중 검색어 증강 서비스를 초기화해 Tauri 상태에 등록합니다.
            let llm_service = services::LlmService::new().map_err(|err| {
                tracing::error!(
                    trace_id = %setup_trace_id,
                    error = %err,
                    "LLM 다중 검색어 증강 서비스 초기화에 실패했습니다."
                );
                Box::<dyn std::error::Error>::from(err)
            })?;
            app.manage(llm_service);

            // 브라우저 유저스크립트 연동을 위한 인메모리 Active Job 세션 관리자 등록 및 로컬 Axum HTTP 서버를 백그라운드 실행합니다.
            let session_service = services::SessionService::new();
            app.manage(session_service.clone());

            let axum_state = controllers::axum_api_controller::AxumAppState {
                db_pool: db_pool_for_axum,
                session_service,
                event_emitter: std::sync::Arc::new(app.handle().clone()),
            };
            tauri::async_runtime::spawn(async move {
                if let Err(err) = controllers::axum_api_controller::run_axum_server(axum_state).await
                {
                    tracing::error!(
                        code = %err.code,
                        trace_id = %err.trace_id,
                        "로컬 Axum 세션 서버가 오류로 중단되었지만 Tauri 데스크톱 앱은 정상 유지됩니다: {}",
                        err.message
                    );
                }
            });

            tracing::info!(
                trace_id = %setup_trace_id,
                db_path = %db_path.display(),
                "SQLite 데이터베이스 연결 풀, CrawlService, LlmService 및 SessionService/Axum 서버 등록을 완료했습니다."
            );

            // 인앱 공고 웹뷰에서 사용자가 최종 제출 시 방출하는 `app://job-applied` 이벤트를 수신해 SQLite 상태를 `APPLIED`로 영속화합니다.
            app.listen("app://job-applied", move |event| {
                let Ok(payload) = serde_json::from_str::<serde_json::Value>(event.payload()) else {
                    return;
                };
                let Some(job_id) = payload
                    .get("jobId")
                    .or_else(|| payload.get("job_id"))
                    .and_then(|v| v.as_i64())
                else {
                    return;
                };
                let event_trace_id = utils::trace_util::generate_trace_id();
                if let Err(err) = repositories::JobRepository::update_job_status(
                    &db_pool_for_webview_event,
                    job_id,
                    models::JobStatus::APPLIED,
                    None,
                    &event_trace_id,
                ) {
                    tracing::error!(
                        trace_id = %event_trace_id,
                        job_id = job_id,
                        error = %err,
                        "인앱 웹뷰 지원 완료(app://job-applied) DB 상태 갱신에 실패했습니다."
                    );
                } else {
                    tracing::info!(
                        trace_id = %event_trace_id,
                        job_id = job_id,
                        "인앱 웹뷰 지원 완료(app://job-applied) DB 상태를 APPLIED로 갱신했습니다."
                    );
                }
            });

            // Windows 11 포커싱 시 시스템 강조색(파란색)으로 타이틀바가 변하지 않도록 검은색 캡션을 강제 적용합니다.
            #[cfg(target_os = "windows")]
            if let Some(main_window) = app.get_webview_window("main") {
                apply_windows_dark_caption(&main_window);
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            controllers::health_check,
            controllers::profile_controller::generate_search_keywords,
            controllers::profile_controller::recommend_blacklist_keywords,
            controllers::profile_controller::get_profiles,
            controllers::profile_controller::save_profile,
            controllers::profile_controller::delete_profile,
            controllers::settings_controller::get_settings,
            controllers::settings_controller::save_settings,
            controllers::settings_controller::save_global_skills,
            controllers::settings_controller::open_social_auth_webview,
            controllers::settings_controller::unlink_social_session,
            controllers::job_controller::get_job_postings,
            controllers::job_controller::get_profile_job_counts,
            controllers::job_controller::clear_new_jobs_for_profile,
            controllers::job_controller::crawl_jobs,
            controllers::job_controller::open_job_for_apply,
            controllers::job_controller::open_job_webview,
            controllers::job_controller::update_webview_bounds,
            controllers::job_controller::close_webview,
            controllers::job_controller::open_external_url,
            controllers::job_controller::update_job_status,
        ])
        .run(tauri::generate_context!())
        .expect("JobPilot Tauri 애플리케이션 실행 중 오류가 발생했습니다");
}

/// Windows DWM API를 동적 로드해 창 포커스 여부와 무관하게 타이틀바를 검은색(`#000000`)으로 고정합니다.
#[cfg(target_os = "windows")]
fn apply_windows_dark_caption(window: &tauri::WebviewWindow) {
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryA(lp_lib_file_name: *const u8) -> *mut c_void;
        fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const u8) -> *mut c_void;
    }

    type DwmSetWindowAttributeFn =
        unsafe extern "system" fn(*mut c_void, u32, *const c_void, u32) -> i32;

    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const DWMWA_BORDER_COLOR: u32 = 34;
    const DWMWA_CAPTION_COLOR: u32 = 35;

    let Ok(hwnd) = window.hwnd() else {
        return;
    };

    unsafe {
        let dwmapi = LoadLibraryA(c"dwmapi.dll".as_ptr().cast());
        if dwmapi.is_null() {
            return;
        }
        let proc = GetProcAddress(dwmapi, c"DwmSetWindowAttribute".as_ptr().cast());
        if proc.is_null() {
            return;
        }
        let set_attr: DwmSetWindowAttributeFn = std::mem::transmute(proc);

        let hwnd_ptr = hwnd.0;
        let dark_mode: i32 = 1;
        let black_caption: u32 = 0x0000_0000;
        let dark_border: u32 = 0x0010_0804;

        let _ = set_attr(
            hwnd_ptr,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const dark_mode).cast(),
            std::mem::size_of::<i32>() as u32,
        );
        let _ = set_attr(
            hwnd_ptr,
            DWMWA_CAPTION_COLOR,
            (&raw const black_caption).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        let _ = set_attr(
            hwnd_ptr,
            DWMWA_BORDER_COLOR,
            (&raw const dark_border).cast(),
            std::mem::size_of::<u32>() as u32,
        );
    }
}
