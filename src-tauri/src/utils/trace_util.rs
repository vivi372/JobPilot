//! 분산 추적 식별자(`x-trace-id`) 생성, 정규화 및 `tracing` 로깅 포맷터 유틸리티 모듈.

use std::fmt::{self, Write as _};
use tracing::field::{Field, Visit};
use tracing::{Event, Id, Level, Subscriber};
use tracing_subscriber::fmt::format::{FormatEvent, FormatFields, Writer};
use tracing_subscriber::fmt::FmtContext;
use tracing_subscriber::layer::{Context, SubscriberExt};
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, Layer};

/// HTTP 및 IPC 계층에서 분산 추적 식별자 전달에 사용하는 표준 헤더 이름.
#[allow(dead_code)] // Task 03~08 Axum HTTP 미들웨어 및 크롤러 전파 계층에서 사용 예정
pub const TRACE_ID_HEADER: &str = "x-trace-id";

/// 스팬 확장 저장소(`Extensions`)에 정규화된 `trace_id`를 보관하기 위한 래퍼 타입.
#[derive(Debug, Clone)]
struct TraceIdExtension(String);

/// 스팬 필드에서 `trace_id` 문자열을 추출하는 `tracing` 필드 방문자.
struct TraceIdSpanVisitor {
    /// 추출된 `trace_id` 값(유효한 값이 없으면 `None`).
    trace_id: Option<String>,
}

impl TraceIdSpanVisitor {
    /// 비어 있는 `TraceIdSpanVisitor` 인스턴스를 생성합니다.
    ///
    /// - 목적: 스팬 생성 또는 필드 기록 시 `trace_id` 필드를 안전하게 수집하기 위해 초기화합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 초기화된 `TraceIdSpanVisitor`
    /// - 에러: 없음
    fn new() -> Self {
        Self { trace_id: None }
    }

    /// 원시 필드 값 문자열에서 따옴표를 제거하고 무의미한 자리표시자 여부를 검사하여 유효한 `trace_id`만 저장합니다.
    ///
    /// - 목적: `tracing::field::Empty`, `None`, `-`, 빈 문자열 등 유효하지 않은 값이 스팬의 기존 `trace_id`를 덮어쓰지 않도록 보호합니다.
    /// - 입력/인자: `raw` - 디버그 또는 문자열 포맷으로 전달된 원시 값
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 없음
    fn try_accept(&mut self, raw: &str) {
        let trimmed = raw.trim();
        let unquoted = trimmed
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .unwrap_or(trimmed)
            .trim();

        if unquoted.is_empty()
            || unquoted == "-"
            || unquoted == "None"
            || unquoted == "Empty"
        {
            return;
        }

        self.trace_id = Some(unquoted.to_string());
    }
}

impl Visit for TraceIdSpanVisitor {
    /// 문자열 타입으로 기록된 `trace_id` 필드를 방문합니다.
    ///
    /// - 목적: `&str` 형태로 기록된 `trace_id` 값을 추출합니다.
    /// - 입력/인자: `field` - 필드 메타데이터, `value` - 문자열 필드 값
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 없음
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "trace_id" {
            self.try_accept(value);
        }
    }

    /// 디버그 포맷으로 기록된 `trace_id` 필드를 방문합니다.
    ///
    /// - 목적: `%trace_id` 또는 `?trace_id` 형태로 기록된 `trace_id` 값을 추출합니다.
    /// - 입력/인자: `field` - 필드 메타데이터, `value` - `Debug` 트레이트 구현체
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 없음
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        if field.name() == "trace_id" {
            let formatted = format!("{value:?}");
            self.try_accept(&formatted);
        }
    }
}

/// 스팬 생성 및 동적 필드 기록 시 `trace_id`를 추출해 스팬 확장에 저장하는 커스텀 `tracing` 레이어.
#[derive(Debug, Default)]
pub struct TraceIdLayer;

impl<S> Layer<S> for TraceIdLayer
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    /// 새 스팬이 생성될 때 `trace_id` 필드를 추출해 스팬 확장 저장소에 기록합니다.
    ///
    /// - 목적: `create_request_span` 등으로 생성된 스팬의 초기 `trace_id`를 하위 이벤트에서 조회할 수 있도록 저장합니다.
    /// - 입력/인자: `attrs` - 스팬 생성 속성, `id` - 생성된 스팬 ID, `ctx` - 레이어 컨텍스트
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 없음
    fn on_new_span(&self, attrs: &tracing::span::Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        let mut visitor = TraceIdSpanVisitor::new();
        attrs.record(&mut visitor);

        if let (Some(trace_id), Some(span)) = (visitor.trace_id, ctx.span(id)) {
            span.extensions_mut().replace(TraceIdExtension(trace_id));
        }
    }

    /// 기존 스팬에 지연 기록(`Span::record`)이 발생할 때 `trace_id`를 갱신합니다.
    ///
    /// - 목적: `#[tracing::instrument(fields(trace_id = tracing::field::Empty))]` 패턴에서 본문 실행 중 확정된 `trace_id`를 스팬에 반영합니다.
    /// - 입력/인자: `id` - 대상 스팬 ID, `values` - 기록된 필드 묶음, `ctx` - 레이어 컨텍스트
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 없음
    fn on_record(&self, id: &Id, values: &tracing::span::Record<'_>, ctx: Context<'_, S>) {
        let mut visitor = TraceIdSpanVisitor::new();
        values.record(&mut visitor);

        if let (Some(trace_id), Some(span)) = (visitor.trace_id, ctx.span(id)) {
            span.extensions_mut().replace(TraceIdExtension(trace_id));
        }
    }
}

/// 로그 이벤트에서 `trace_id`, 본문 `message`, 그리고 부가 필드(`return`, `error` 등)를 수집하는 방문자.
struct EventFieldVisitor {
    /// 이벤트 자체에 명시된 `trace_id`(있는 경우 우선 사용).
    trace_id: Option<String>,
    /// 로그의 주 메시지 문자열.
    message: Option<String>,
    /// `trace_id`와 `message` 외의 부가 필드 목록(`key=value` 형식).
    extra_fields: Vec<String>,
}

impl EventFieldVisitor {
    /// 비어 있는 `EventFieldVisitor` 인스턴스를 생성합니다.
    ///
    /// - 목적: 단일 로그 이벤트 포맷팅 시 이벤트 내부 필드를 한 번에 파싱하기 위해 초기화합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 초기화된 `EventFieldVisitor`
    /// - 에러: 없음
    fn new() -> Self {
        Self {
            trace_id: None,
            message: None,
            extra_fields: Vec::new(),
        }
    }

    /// 수집된 `message`와 `extra_fields`를 하나의 출력 본문 문자열로 조합합니다.
    ///
    /// - 목적: 일반 로그 메시지뿐만 아니라 `#[tracing::instrument(ret, err)]`가 생성하는 `return`/`error` 로그도 누락 없이 표시합니다.
    /// - 입력/인자: 없음 (`self` 소유권 소비)
    /// - 반환값: 포맷팅된 로그 본문 문자열
    /// - 에러: 없음
    fn into_combined_message(self) -> String {
        match (self.message, self.extra_fields.is_empty()) {
            (Some(msg), true) => msg,
            (Some(msg), false) => format!("{msg} {}", self.extra_fields.join(" ")),
            (None, false) => self.extra_fields.join(" "),
            (None, true) => String::new(),
        }
    }
}

impl Visit for EventFieldVisitor {
    /// 문자열 타입 이벤트 필드를 방문해 `trace_id`, `message`, 또는 부가 필드로 분류합니다.
    ///
    /// - 목적: 문자열 필드를 불필요한 따옴표 이스케이프 없이 깔끔하게 수집합니다.
    /// - 입력/인자: `field` - 필드 메타데이터, `value` - 문자열 필드 값
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 없음
    fn record_str(&mut self, field: &Field, value: &str) {
        match field.name() {
            "trace_id" => {
                let mut span_visitor = TraceIdSpanVisitor::new();
                span_visitor.try_accept(value);
                if span_visitor.trace_id.is_some() {
                    self.trace_id = span_visitor.trace_id;
                }
            }
            "message" => {
                self.message = Some(value.to_string());
            }
            other => {
                self.extra_fields.push(format!("{other}={value}"));
            }
        }
    }

    /// 디버그 포맷 이벤트 필드를 방문해 `trace_id`, `message`, 또는 부가 필드로 분류합니다.
    ///
    /// - 목적: `#[tracing::instrument(ret, err)]`의 반환/에러 필드 및 일반 디버그 필드를 빠짐없이 수집합니다.
    /// - 입력/인자: `field` - 필드 메타데이터, `value` - `Debug` 구현 값
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 없음
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        match field.name() {
            "trace_id" => {
                let mut span_visitor = TraceIdSpanVisitor::new();
                span_visitor.try_accept(&format!("{value:?}"));
                if span_visitor.trace_id.is_some() {
                    self.trace_id = span_visitor.trace_id;
                }
            }
            "message" => {
                let mut buf = String::new();
                let _ = write!(&mut buf, "{value:?}");
                self.message = Some(buf);
            }
            other => {
                self.extra_fields.push(format!("{other}={value:?}"));
            }
        }
    }
}

/// `[YYYY-MM-DD HH:MM:SS.SSS] [LEVEL] [TARGET] [trace_id] 메시지` 규격을 출력하는 커스텀 로그 포맷터.
#[derive(Debug, Default)]
pub struct JobPilotLogFormatter;

impl<S, N> FormatEvent<S, N> for JobPilotLogFormatter
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    /// `tracing` 이벤트를 JobPilot 표준 로그 라인 규격으로 직렬화해 출력 라이터에 씁니다.
    ///
    /// - 목적: 로컬 타임스탬프, 로그 레벨, 모듈 타겟, 추적 ID, 메시지/부가 필드를 일관된 형식으로 기록합니다.
    /// - 입력/인자: `ctx` - 스팬 조회 컨텍스트, `writer` - 출력 버퍼 라이터, `event` - 대상 로그 이벤트
    /// - 반환값: 출력 성공 시 `Ok(())`
    /// - 에러: 라이터 쓰기 실패 시 `std::fmt::Error` 반환
    fn format_event(
        &self,
        ctx: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        let mut visitor = EventFieldVisitor::new();
        event.record(&mut visitor);

        // 이벤트 자체에 trace_id가 없으면 가장 안쪽 스팬부터 바깥쪽으로 거슬러 올라가며 조회합니다.
        let resolved_trace_id = visitor
            .trace_id
            .take()
            .or_else(|| {
                ctx.event_scope().and_then(|mut scope| {
                    scope.find_map(|span| {
                        span.extensions()
                            .get::<TraceIdExtension>()
                            .map(|ext| ext.0.clone())
                    })
                })
            })
            .unwrap_or_else(|| "-".to_string());

        let timestamp = chrono::Local::now()
            .format("%Y-%m-%d %H:%M:%S%.3f")
            .to_string();
        let metadata = event.metadata();
        let message = visitor.into_combined_message();
        let line = format_log_line(
            &timestamp,
            metadata.level(),
            metadata.target(),
            &resolved_trace_id,
            &message,
        );

        writeln!(writer, "{line}")
    }
}

/// UUID v4 규격(하이픈 포함 36자리)의 신규 `trace_id`를 생성합니다.
///
/// - 목적: 요청 진입 시점 또는 누락된 추적 ID 복구 시 전역적으로 고유한 분산 추적 식별자를 발급합니다.
/// - 입력/인자: 없음
/// - 반환값: 소문자 하이픈 포함 36자리 UUID v4 문자열
/// - 에러: 없음
pub fn generate_trace_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// 입력된 `trace_id`를 정규화하고, 비어 있거나 공백만 있는 경우 새 UUID v4를 발급합니다.
///
/// - 목적: 외부 입력에서 빈 `trace_id`가 전달되더라도 로그와 에러 응답의 추적성이 끊기지 않도록 보장합니다.
/// - 입력/인자: `trace_id` - 검사할 추적 ID 문자열 슬라이스
/// - 반환값: 앞뒤 공백이 제거된 기존 `trace_id` 또는 신규 발급된 UUID v4 문자열
/// - 에러: 없음
pub fn normalize_or_generate_trace_id(trace_id: &str) -> String {
    let trimmed = trace_id.trim();
    if trimmed.is_empty() {
        generate_trace_id()
    } else {
        trimmed.to_string()
    }
}

/// 선택적(`Option<&str>`) `trace_id` 인자를 해석하여 항상 유효한 `trace_id` 문자열을 반환합니다.
///
/// - 목적: Tauri IPC 커맨드 등에서 `Option<String>` 형태로 전달된 추적 ID를 단일 경로로 정규화합니다.
/// - 입력/인자: `trace_id` - 선택적 추적 ID 문자열 참조
/// - 반환값: 유효한 `trace_id` 문자열(없거나 공백이면 새 UUID v4)
/// - 에러: 없음
pub fn resolve_trace_id(trace_id: Option<&str>) -> String {
    normalize_or_generate_trace_id(trace_id.unwrap_or(""))
}

/// 전달받은 `trace_id`를 정규화하여 `request` 이름의 `tracing::Span`에 바인딩해 반환합니다.
///
/// - 목적: 서비스/크롤러/리포지토리 비동기 및 동기 작업 전체에 `trace_id` 문맥을 전파합니다.
/// - 입력/인자: `trace_id` - 바인딩할 추적 ID 문자열 슬라이스(공백/빈 값 허용)
/// - 반환값: `trace_id` 필드가 기록된 `tracing::Span`
/// - 에러: 없음
#[allow(dead_code)] // Task 02~08 Axum/비즈니스 계층 요청 스팬 바인딩에서 사용 예정
pub fn create_request_span(trace_id: &str) -> tracing::Span {
    let resolved = normalize_or_generate_trace_id(trace_id);
    tracing::info_span!("request", trace_id = %resolved)
}

/// 단일 로그 라인을 `[YYYY-MM-DD HH:MM:SS.SSS] [LEVEL] [TARGET] [trace_id] 메시지` 규격으로 조립합니다.
///
/// - 목적: 포맷터 런타임 출력과 단위 테스트 검증이 동일한 순수 포맷 함수를 공유하도록 합니다.
/// - 입력/인자: `timestamp` - 포맷된 시각 문자열, `level` - 로그 레벨, `target` - 모듈 경로, `trace_id` - 추적 ID, `message` - 로그 본문
/// - 반환값: 표준 규격에 맞춰 조립된 로그 라인 문자열
/// - 에러: 없음
pub fn format_log_line(
    timestamp: &str,
    level: &Level,
    target: &str,
    trace_id: &str,
    message: &str,
) -> String {
    format!("[{timestamp}] [{level}] [{target}] [{trace_id}] {message}")
}

/// 전역 `tracing-subscriber` 로깅 파이프라인을 초기화합니다.
///
/// - 목적: `RUST_LOG` 환경 필터(기본 `info`), `TraceIdLayer`, 표준 출력 포맷터, 그리고(테스트 외 환경에서) 파일 로거(`logs/jobpilot.log`)를 등록합니다.
/// - 입력/인자: 없음
/// - 반환값: 없음 (`()` 반환)
/// - 에러: 중복 초기화 시 `.try_init()`을 통해 패닉 없이 무시하며, 로그 파일 생성 실패 시에도 콘솔 로깅은 정상 동작합니다.
pub fn init_tracing() {
    #[cfg(not(test))]
    let env_filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    // 테스트 빌드에서는 병렬 테스트 중 db::query 콜사이트 interest가 never로 캐싱되지 않도록 debug를 허용합니다.
    #[cfg(test)]
    let env_filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,db::query=debug"));

    let stdout_layer = tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .event_format(JobPilotLogFormatter);

    // 테스트 실행 시 작업 디렉터리에 런타임 로그 파일이 남지 않도록 비테스트 빌드에서만 파일 로거를 활성화합니다.
    #[cfg(not(test))]
    let file_layer = {
        let log_file = std::fs::create_dir_all("logs").ok().and_then(|()| {
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open("logs/jobpilot.log")
                .ok()
        });

        log_file.map(|file| {
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(std::sync::Mutex::new(file))
                .event_format(JobPilotLogFormatter)
        })
    };

    #[cfg(not(test))]
    let _ = tracing_subscriber::registry()
        .with(env_filter)
        .with(TraceIdLayer)
        .with(stdout_layer)
        .with(file_layer)
        .try_init();

    #[cfg(test)]
    let _ = tracing_subscriber::registry()
        .with(env_filter)
        .with(TraceIdLayer)
        .with(stdout_layer)
        .try_init();
}

/// 테스트 실행 중 전역 `tracing` 구독자(`init_tracing`)와 스레드 로컬 `with_default` 구독자 간 interest 경합을 방지하기 위한 프로세스 전역 직렬화 뮤텍스.
#[cfg(test)]
static TEST_TRACING_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// 테스트에서 전역/스레드 로컬 `tracing` 구독자를 조작하기 전에 직렬화 락을 획득합니다.
///
/// - 목적: `cargo test` 병렬 실행 시 `init_tracing()`과 `tracing::subscriber::with_default` 간의 callsite interest 경합을 방지합니다.
/// - 입력/인자: 없음
/// - 반환값: 포이즌 복구가 적용된 `std::sync::MutexGuard<'static, ()>`
/// - 에러: 패닉으로 뮤텍스가 포이즌된 경우에도 내부 가드를 안전하게 복구하여 반환합니다.
#[cfg(test)]
pub(crate) fn lock_tracing_for_test() -> std::sync::MutexGuard<'static, ()> {
    let guard = TEST_TRACING_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    // 전역 NoSubscriber가 db::query 콜사이트를 never로 캐싱하지 않도록 테스트용 전역 구독자를 선초기화합니다.
    init_tracing();
    guard
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `generate_trace_id()`가 유효한 36자리 UUID v4 문자열을 반환하는지 검증합니다.
    ///
    /// - 목적: 발급된 식별자의 길이, 하이픈 형식, UUID 버전(`Version::Random`)을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 검증 단언 실패 시 패닉
    #[test]
    fn test_generate_trace_id_returns_valid_uuid_v4() {
        let trace_id = generate_trace_id();
        assert_eq!(trace_id.len(), 36);
        let parsed = uuid::Uuid::parse_str(&trace_id).expect("유효한 UUID 문자열이어야 합니다");
        assert_eq!(parsed.get_version(), Some(uuid::Version::Random));
    }

    /// 빈 문자열 및 공백 문자열 입력 시 새 UUID v4를 자동 대체 발급하는지 검증합니다.
    ///
    /// - 목적: 누락되거나 공백만 포함된 `trace_id`에 대한 방어 로직을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 검증 단언 실패 시 패닉
    #[test]
    fn test_normalize_or_generate_trace_id_handles_empty_and_whitespace() {
        let from_empty = normalize_or_generate_trace_id("");
        let from_spaces = normalize_or_generate_trace_id("   \t\n  ");

        assert_eq!(from_empty.len(), 36);
        assert_eq!(from_spaces.len(), 36);

        let parsed_empty =
            uuid::Uuid::parse_str(&from_empty).expect("빈 문자열 대체 값은 유효한 UUID여야 합니다");
        let parsed_spaces =
            uuid::Uuid::parse_str(&from_spaces).expect("공백 문자열 대체 값은 유효한 UUID여야 합니다");

        assert_eq!(parsed_empty.get_version(), Some(uuid::Version::Random));
        assert_eq!(parsed_spaces.get_version(), Some(uuid::Version::Random));
        assert_ne!(from_empty, from_spaces);
    }

    /// 유효한 사용자 지정 `trace_id`가 주어졌을 때 앞뒤 공백만 정리하고 원문을 보존하는지 검증합니다.
    ///
    /// - 목적: 기존 요청에서 전달된 `x-trace-id`가 덮어쓰이지 않고 그대로 유지됨을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 검증 단언 실패 시 패닉
    #[test]
    fn test_normalize_or_generate_trace_id_preserves_custom_value() {
        let preserved = normalize_or_generate_trace_id("custom-trace-123");
        assert_eq!(preserved, "custom-trace-123");

        let trimmed = normalize_or_generate_trace_id("  custom-trace-123  ");
        assert_eq!(trimmed, "custom-trace-123");
    }

    /// `create_request_span("")` 실행 및 `format_log_line(...)` 출력 규격을 검증합니다.
    ///
    /// - 목적: 빈 입력으로 요청 스팬을 생성할 때 유효한 스팬이 활성화되고, 로그 라인 포맷이 규격과 일치함을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 검증 단언 실패 시 패닉
    #[test]
    fn test_create_request_span_and_format_log_line() {
        let _tracing_guard = lock_tracing_for_test();
        init_tracing();

        let span = create_request_span("");
        assert_eq!(span.metadata().map(|m| m.name()), Some("request"));

        let _guard = span.enter();
        tracing::info!("요청 스팬 내부 로그 테스트");

        let sample_trace_id = generate_trace_id();
        let line = format_log_line(
            "2026-12-02 20:45:00.123",
            &Level::INFO,
            "job_pilot::utils::trace_util",
            &sample_trace_id,
            "상태 점검 완료",
        );

        assert_eq!(
            line,
            format!(
                "[2026-12-02 20:45:00.123] [INFO] [job_pilot::utils::trace_util] [{sample_trace_id}] 상태 점검 완료"
            )
        );
    }

    /// 테스트 실행 중 `JobPilotLogFormatter` 출력을 메모리에 캡처하기 위한 공유 버퍼 라이터.
    #[derive(Clone)]
    struct SharedLogBuffer(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for SharedLogBuffer {
        /// 바이트 슬라이스를 내부 공유 버퍼에 추가합니다.
        ///
        /// - 목적: 테스트 단언에서 실제 포맷팅된 로그 라인을 검사할 수 있도록 기록합니다.
        /// - 입력/인자: `buf` - 기록할 바이트 슬라이스
        /// - 반환값: 기록된 바이트 수(`Ok(buf.len())`)
        /// - 에러: 뮤텍스 잠금 실패 시 패닉
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .expect("로그 버퍼 잠금 획득에 실패했습니다")
                .extend_from_slice(buf);
            Ok(buf.len())
        }

        /// 출력 버퍼 플러시를 수행합니다.
        ///
        /// - 목적: `std::io::Write` 트레이트 계약을 충족합니다.
        /// - 입력/인자: 없음
        /// - 반환값: 항상 `Ok(())`
        /// - 에러: 없음
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// `TraceIdLayer`와 `JobPilotLogFormatter`가 실제 출력에서 중첩 스팬, `Empty`/`None` 무시 및 지연 `record`를 올바르게 처리하는지 검증합니다.
    ///
    /// - 목적: 순수 `format_log_line` 헬퍼뿐만 아니라 실제 `tracing_subscriber` 파이프라인 출력이 `[YYYY-MM-DD HH:MM:SS.SSS] [LEVEL] [TARGET] [trace_id] 메시지` 규격을 준수함을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 정규표현식 또는 로그 포맷 단언 실패 시 패닉
    #[test]
    fn test_trace_id_layer_and_formatter_capture_nested_and_recorded_spans() {
        let _tracing_guard = lock_tracing_for_test();
        let buffer = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let writer_buf = SharedLogBuffer(std::sync::Arc::clone(&buffer));

        let subscriber = tracing_subscriber::registry()
            .with(EnvFilter::new("info"))
            .with(TraceIdLayer)
            .with(
                tracing_subscriber::fmt::layer()
                    .with_ansi(false)
                    .with_writer(move || writer_buf.clone())
                    .event_format(JobPilotLogFormatter),
            );

        tracing::subscriber::with_default(subscriber, || {
            // 1) 스팬 밖에서는 trace_id가 '-'로 출력되어야 합니다.
            tracing::info!("스팬 외부 로그");

            // 2) 바깥쪽 스팬 진입
            let outer = create_request_span("outer-trace-001");
            let _outer_guard = outer.enter();
            tracing::info!("바깥 스팬 로그");

            // 3) Empty로 시작해 None/?Empty를 거쳐 지연 record되는 안쪽 스팬
            let deferred = tracing::info_span!(
                "deferred_op",
                trace_id = tracing::field::Empty,
                opt = ?Option::<String>::None
            );
            {
                let _deferred_guard = deferred.enter();
                // Empty 상태에서는 바깥쪽 스팬의 trace_id가 유지되어야 합니다.
                tracing::info!("지연 기록 전 로그");

                // 무의미한 자리표시자("-", "None", "Empty")는 기존 trace_id를 덮어쓰지 않아야 합니다.
                deferred.record("trace_id", "-");
                deferred.record("trace_id", "None");
                deferred.record("trace_id", "Empty");
                tracing::info!("무효 값 기록 후 로그");

                // 유효한 trace_id 기록 시 안쪽 스팬의 trace_id로 전환되어야 합니다.
                deferred.record("trace_id", "inner-trace-002");
                tracing::info!("유효 값 기록 후 로그");
            }

            // 4) 안쪽 스팬 종료 후 다시 바깥 스팬 trace_id로 복구되어야 합니다.
            tracing::info!("안쪽 스팬 종료 후 로그");
        });

        let output = String::from_utf8(
            buffer
                .lock()
                .expect("로그 버퍼 잠금 획득에 실패했습니다")
                .clone(),
        )
        .expect("로그 출력은 유효한 UTF-8이어야 합니다");
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(lines.len(), 6, "6개의 로그 라인이 출력되어야 합니다: {output}");

        let line_pattern = regex::Regex::new(
            r"^\[\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}\.\d{3}\] \[INFO\] \[job_pilot::utils::trace_util::tests\] \[([^\]]+)\] .+$",
        )
        .expect("로그 라인 정규식 컴파일에 실패했습니다");

        let captured_ids: Vec<&str> = lines
            .iter()
            .map(|line| {
                let caps = line_pattern
                    .captures(line)
                    .unwrap_or_else(|| panic!("표준 로그 포맷과 일치하지 않습니다: {line}"));
                caps.get(1).expect("trace_id 캡처 그룹").as_str()
            })
            .collect();

        assert_eq!(
            captured_ids,
            vec![
                "-",
                "outer-trace-001",
                "outer-trace-001",
                "outer-trace-001",
                "inner-trace-002",
                "outer-trace-001",
            ]
        );
    }
}
