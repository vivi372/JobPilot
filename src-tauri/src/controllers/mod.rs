//! IPC 커맨드 및 향후 HTTP 라우팅 진입점 역할을 담당하는 컨트롤러 계층 모듈.
//! 본 계층은 요청 언패킹, `trace_id` 스팬 바인딩 및 하위 계층 위임만 수행하며 비즈니스/DB 로직을 포함하지 않습니다.

/// 브라우저 유저스크립트 연동 로컬 Axum REST API 컨트롤러 모듈.
pub mod axum_api_controller;
/// 채용 공고 조회·크롤링·지원 세션 열기·상태 변경 IPC 커맨드 컨트롤러 모듈.
pub mod job_controller;
/// 직무 프로필 조회·저장 및 AI 검색 키워드 증강 IPC 커맨드 컨트롤러 모듈.
pub mod profile_controller;
/// 앱 전역 설정 조회·저장 IPC 커맨드 컨트롤러 모듈.
pub mod settings_controller;

#[allow(unused_imports)] // Tauri 커맨드 직접 경로 외 모듈 루트 재노출 호환성 유지
pub use profile_controller::generate_search_keywords;

use crate::utils::error_util::AppErrorResponse;
use crate::utils::trace_util;

/// 백엔드 상태 점검(`health_check`) 커맨드의 응답 페이로드 구조체.
#[derive(Debug, serde::Serialize)]
pub struct HealthStatus {
    /// 애플리케이션 상태 문자열(`"ok"`).
    pub status: &'static str,
    /// 요청 처리에 사용되거나 자동 발급된 분산 추적 식별자(`x-trace-id`).
    pub trace_id: String,
}

/// 백엔드 애플리케이션 및 로깅 파이프라인의 정상 동작 여부를 점검하는 Tauri IPC 커맨드입니다.
///
/// - 목적: 프론트엔드에서 전달된 `trace_id`를 정규화해 현재 스팬에 바인딩한 뒤 정상 상태 응답을 반환합니다.
/// - 입력/인자: `trace_id` - 프론트엔드가 주입한 선택적 추적 식별자(`None` 또는 공백 시 새 UUID v4 발급)
/// - 반환값: 정상 시 `Ok(HealthStatus { status: "ok", trace_id })`
/// - 에러: 실패 시 표준화된 `AppErrorResponse` 반환(현재 기본 점검 경로에서는 에러를 발생시키지 않음)
#[tauri::command]
#[tracing::instrument(skip_all, fields(trace_id = tracing::field::Empty), ret, err)]
pub fn health_check(trace_id: Option<String>) -> Result<HealthStatus, AppErrorResponse> {
    let resolved = trace_util::resolve_trace_id(trace_id.as_deref());
    // 반환(`ret`) 로그에도 확정된 trace_id가 출력되도록 로그 기록과 반환 직전에 스팬 필드를 즉시 바인딩합니다.
    tracing::Span::current().record("trace_id", resolved.as_str());
    tracing::info!("상태 점검 요청 처리 완료");

    Ok(HealthStatus {
        status: "ok",
        trace_id: resolved,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::EnvFilter;

    /// 컨트롤러 스팬 전파 테스트에서 로그 출력을 수집하기 위한 공유 버퍼 라이터.
    #[derive(Clone)]
    struct TestBuffer(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for TestBuffer {
        /// 바이트 슬라이스를 공유 테스트 버퍼에 기록합니다.
        ///
        /// - 목적: `health_check` 실행 시 생성된 모든 로그 라인을 메모리에서 검증합니다.
        /// - 입력/인자: `buf` - 기록할 바이트 슬라이스
        /// - 반환값: 기록된 바이트 수
        /// - 에러: 뮤텍스 잠금 실패 시 패닉
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .expect("테스트 로그 버퍼 잠금 실패")
                .extend_from_slice(buf);
            Ok(buf.len())
        }

        /// 버퍼 플러시를 수행합니다.
        ///
        /// - 목적: `std::io::Write` 구현 요구사항을 충족합니다.
        /// - 입력/인자: 없음
        /// - 반환값: `Ok(())`
        /// - 에러: 없음
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// `health_check`의 `#[tracing::instrument(..., ret, err)]` 본문 로그와 반환 로그 모두에 확정된 `trace_id`가 바인딩되는지 검증합니다.
    ///
    /// - 목적: `Span::current().record("trace_id", ...)` 호출이 내부 `info!` 라인과 `ret` 자동 종료 라인 모두에서 `[-]`나 `[None]`이 아닌 실제 `trace_id`를 출력함을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 포맷 불일치 또는 `trace_id` 누락 시 패닉
    #[test]
    fn test_health_check_propagates_trace_id_to_body_and_return_logs() {
        let _tracing_guard = trace_util::lock_tracing_for_test();
        let buffer = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let writer = TestBuffer(std::sync::Arc::clone(&buffer));

        let subscriber = tracing_subscriber::registry()
            .with(EnvFilter::new("info"))
            .with(trace_util::TraceIdLayer)
            .with(
                tracing_subscriber::fmt::layer()
                    .with_ansi(false)
                    .with_writer(move || writer.clone())
                    .event_format(trace_util::JobPilotLogFormatter),
            );

        let custom_result = tracing::subscriber::with_default(subscriber, || {
            tracing::callsite::rebuild_interest_cache();
            let custom = health_check(Some("health-custom-777".to_string()))
                .expect("명시적 trace_id 상태 점검은 성공해야 합니다");
            let generated = health_check(None)
                .expect("빈 trace_id 상태 점검은 UUID 자동 발급으로 성공해야 합니다");
            (custom, generated)
        });

        assert_eq!(custom_result.0.status, "ok");
        assert_eq!(custom_result.0.trace_id, "health-custom-777");
        assert_eq!(custom_result.1.status, "ok");
        assert_eq!(custom_result.1.trace_id.len(), 36);

        let output = String::from_utf8(
            buffer
                .lock()
                .expect("테스트 로그 버퍼 잠금 실패")
                .clone(),
        )
        .expect("로그 출력은 UTF-8이어야 합니다");
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(
            lines.len(),
            4,
            "두 번의 health_check 호출에서 본문/ret 총 4개 로그 라인이 출력되어야 합니다: {output}"
        );

        let line_regex = regex::Regex::new(
            r"^\[\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}\.\d{3}\] \[INFO\] \[job_pilot::controllers\] \[([^\]]+)\] .+$",
        )
        .expect("정규식 컴파일 실패");

        for (idx, line) in lines.iter().enumerate() {
            let caps = line_regex
                .captures(line)
                .unwrap_or_else(|| panic!("라인 {idx}가 표준 로그 포맷과 다릅니다: {line}"));
            let logged_trace_id = caps.get(1).expect("trace_id 그룹").as_str();
            assert_ne!(logged_trace_id, "-", "trace_id가 '-'로 누락되면 안 됩니다: {line}");
            assert_ne!(logged_trace_id, "None", "trace_id가 'None'이면 안 됩니다: {line}");
            assert_ne!(logged_trace_id, "Empty", "trace_id가 'Empty'이면 안 됩니다: {line}");
        }

        assert!(
            lines[0].contains("[health-custom-777] 상태 점검 요청 처리 완료"),
            "예상치 못한 본문 로그[0]: {}",
            lines[0]
        );
        assert!(
            lines[1].contains("[health-custom-777]") && lines[1].contains("return=HealthStatus"),
            "예상치 못한 반환 로그[1]: {}",
            lines[1]
        );
        let generated_id = &custom_result.1.trace_id;
        assert!(
            lines[2].contains(&format!("[{generated_id}] 상태 점검 요청 처리 완료")),
            "예상치 못한 본문 로그[2]: {}",
            lines[2]
        );
        assert!(
            lines[3].contains(&format!("[{generated_id}]"))
                && lines[3].contains("return=HealthStatus"),
            "예상치 못한 반환 로그[3]: {}",
            lines[3]
        );
    }
}
