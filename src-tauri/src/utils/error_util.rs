//! 도메인 및 UX 태그 기반의 공통 에러 코드 빌더와 에러 직렬화 유틸리티 모듈.

use serde::Serialize;

use crate::utils::trace_util;

/// 애플리케이션 에러 발생 도메인을 컴파일 타임에 제한하는 열거형.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "UPPERCASE")]
#[allow(dead_code)] // Task 02~08 전체 도메인 계층에서 에러 코드 생성 시 사용 예정
pub enum AppDomain {
    /// 시스템 공통 및 입출력/내부 오류 도메인 (`SYSTEM`).
    System,
    /// SQLite 데이터베이스 계층 도메인 (`DB`).
    Db,
    /// 채용 사이트 크롤링 계층 도메인 (`CRAWL`).
    Crawl,
    /// 사용자 이력/프로필 관리 도메인 (`PROFILE`).
    Profile,
    /// 채용 공고 관리 도메인 (`JOB`).
    Job,
    /// 인증/세션 및 쿠키 관리 도메인 (`AUTH`).
    Auth,
    /// 1차 하드 룰 필터링 도메인 (`FILTER`).
    Filter,
    /// RRF 앙상블 랭킹 및 매칭 점수 산출 도메인 (`RANK`).
    Rank,
    /// Gemini API 연동 LLM 검색어 증강 도메인 (`LLM`).
    Llm,
    /// Active Job 세션 조회·상태 반영 도메인 (`SESSION`).
    Session,
    /// 로컬 Axum HTTP 서버 바인딩 및 요청 처리 도메인 (`AXUM`).
    Axum,
}

#[allow(dead_code)] // Task 02~08 에러 코드 빌더 및 직렬화 경로에서 사용 예정
impl AppDomain {
    /// 도메인 열거형 변형을 규격화된 대문자 토큰 문자열로 반환합니다.
    ///
    /// - 목적: 에러 코드 조합 시 도메인 접두사 문자열을 일관되게 제공합니다.
    /// - 입력/인자: `&self` - 도메인 열거형 참조
    /// - 반환값: 정적 대문자 도메인 문자열 (`"SYSTEM"`, `"DB"` 등)
    /// - 에러: 없음
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::System => "SYSTEM",
            Self::Db => "DB",
            Self::Crawl => "CRAWL",
            Self::Profile => "PROFILE",
            Self::Job => "JOB",
            Self::Auth => "AUTH",
            Self::Filter => "FILTER",
            Self::Rank => "RANK",
            Self::Llm => "LLM",
            Self::Session => "SESSION",
            Self::Axum => "AXUM",
        }
    }
}

impl std::fmt::Display for AppDomain {
    /// 도메인 열거형을 대문자 토큰 문자열로 포맷팅합니다.
    ///
    /// - 목적: 문자열 보간 및 로깅 출력 시 표준 도메인 문자열을 제공합니다.
    /// - 입력/인자: `f` - 포맷 출력 버퍼
    /// - 반환값: 포맷 성공 시 `Ok(())`
    /// - 에러: 버퍼 쓰기 실패 시 `std::fmt::Error`
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// 프론트엔드 UI 피드백 방식(폼/토스트/모달)을 컴파일 타임에 강제하는 UX 태그 열거형.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "UPPERCASE")]
#[allow(dead_code)] // Task 02~08 전체 계층에서 UX 피드백 분류용으로 사용 예정
pub enum UxTag {
    /// `react-hook-form` 입력 필드 인라인 에러 (`FIELD`).
    Field,
    /// Sonner Toast 정보 알림 (`INFO`).
    Info,
    /// Sonner Toast 경고 알림 (`WARN`).
    Warn,
    /// Sonner Toast 일반 에러 알림 (`ERROR`).
    Error,
    /// `[확인]` 단일 버튼 안내 모달 (`ALERT`).
    Alert,
    /// `[확인]`/`[취소]` 선택형 모달 (`CONFIRM`).
    Confirm,
    /// `[재시도]` 버튼을 포함한 치명적 시스템 에러 모달 (`FATAL`).
    Fatal,
}

#[allow(dead_code)] // Task 02~08 에러 코드 빌더 및 UX 태그 문자열 변환에서 사용 예정
impl UxTag {
    /// UX 태그 열거형 변형을 규격화된 대문자 토큰 문자열로 반환합니다.
    ///
    /// - 목적: 에러 코드 조합 및 프론트엔드 자동 분류용 UX 태그 문자열을 제공합니다.
    /// - 입력/인자: `&self` - UX 태그 열거형 참조
    /// - 반환값: 정적 대문자 UX 태그 문자열 (`"FIELD"`, `"ERROR"` 등)
    /// - 에러: 없음
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Field => "FIELD",
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
            Self::Alert => "ALERT",
            Self::Confirm => "CONFIRM",
            Self::Fatal => "FATAL",
        }
    }
}

impl std::fmt::Display for UxTag {
    /// UX 태그 열거형을 대문자 토큰 문자열로 포맷팅합니다.
    ///
    /// - 목적: 문자열 보간 및 로깅 출력 시 표준 UX 태그 문자열을 제공합니다.
    /// - 입력/인자: `f` - 포맷 출력 버퍼
    /// - 반환값: 포맷 성공 시 `Ok(())`
    /// - 에러: 버퍼 쓰기 실패 시 `std::fmt::Error`
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// 상세 원인 문자열을 `[A-Z0-9_]` 규칙으로 정규화하며 비어 있을 경우 `"UNKNOWN"`으로 대체합니다.
///
/// - 목적: `build_error_code`와 `AppError` 생성자가 동일한 정규화 규칙을 공유하도록 보장합니다.
/// - 입력/인자: `detail` - 정규화할 원시 상세 원인 문자열
/// - 반환값: ASCII 대문자·숫자·단일 밑줄로 구성된 정규화 문자열
/// - 에러: 없음
#[allow(dead_code)] // Task 02~08 에러 코드 생성 및 AppError 생성자에서 사용 예정
fn normalize_detail(detail: &str) -> String {
    let mut normalized = String::new();
    // 선행 밑줄을 건너뛰고 연속된 비영숫자 문자를 단일 밑줄로 축약합니다.
    let mut prev_underscore = true;

    for ch in detail.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            normalized.push(ch.to_ascii_uppercase());
            prev_underscore = false;
        } else if !prev_underscore {
            normalized.push('_');
            prev_underscore = true;
        }
    }

    if normalized.ends_with('_') {
        normalized.pop();
    }

    if normalized.is_empty() {
        "UNKNOWN".to_string()
    } else {
        normalized
    }
}

/// `[도메인]_[UX태그]_[상세원인]` 규격을 강제하는 공통 에러 코드를 조립합니다.
///
/// - 목적: 임의 문자열 조합을 배제하고 프론트엔드 UX 분류기 및 로그 파서가 신뢰할 수 있는 표준 코드를 생성합니다.
/// - 입력/인자: `domain` - 도메인 열거형, `ux_tag` - UX 태그 열거형, `detail` - 상세 원인 문자열
/// - 반환값: `{DOMAIN}_{UX_TAG}_{NORMALIZED_DETAIL}` 형식의 에러 코드 문자열
/// - 에러: 없음
#[allow(dead_code)] // Task 02~08 서비스 및 컨트롤러 에러 코드 조합에서 사용 예정
pub fn build_error_code(domain: AppDomain, ux_tag: UxTag, detail: &str) -> String {
    let normalized_detail = normalize_detail(detail);
    format!("{}_{}_{}", domain.as_str(), ux_tag.as_str(), normalized_detail)
}

/// 프론트엔드(IPC) 및 HTTP 응답으로 직렬화되어 전달되는 표준 에러 응답 구조체.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, thiserror::Error)]
#[error("[{code}] {message} (trace_id: {trace_id})")]
pub struct AppErrorResponse {
    /// `[도메인]_[UX태그]_[상세원인]` 규격의 표준 에러 코드.
    pub code: String,
    /// 사용자에게 노출 가능한 친화적 한글 안내 메시지.
    pub message: String,
    /// 에러 발생 시점의 분산 추적 식별자(`x-trace-id`).
    pub trace_id: String,
}

#[allow(dead_code)] // Task 02~08 컨트롤러 및 서비스 계층 응답 생성에서 사용 예정
impl AppErrorResponse {
    /// 도메인, UX 태그, 상세 원인, 메시지, 추적 ID를 받아 표준 `AppErrorResponse`를 생성합니다.
    ///
    /// - 목적: 에러 코드 정규화와 빈 `trace_id` 자동 UUID 발급을 한 번에 수행해 안전한 응답 객체를 생성합니다.
    /// - 입력/인자: `domain` - 에러 도메인, `ux_tag` - UX 태그, `detail` - 상세 원인, `message` - 안내 메시지, `trace_id` - 추적 ID
    /// - 반환값: 정규화된 `code`와 `trace_id`가 담긴 `AppErrorResponse`
    /// - 에러: 없음
    pub fn new(
        domain: AppDomain,
        ux_tag: UxTag,
        detail: impl AsRef<str>,
        message: impl Into<String>,
        trace_id: impl AsRef<str>,
    ) -> Self {
        let code = build_error_code(domain, ux_tag, detail.as_ref());
        let normalized_trace_id = trace_util::normalize_or_generate_trace_id(trace_id.as_ref());
        Self {
            code,
            message: message.into(),
            trace_id: normalized_trace_id,
        }
    }
}

/// 백엔드 내부 계층 전반에서 사용하는 통합 애플리케이션 에러 열거형.
#[derive(Debug, thiserror::Error)]
#[allow(dead_code)] // Task 02~08 서비스/리포지토리/크롤러 계층에서 모든 변형 및 생성자를 사용 예정
pub enum AppError {
    /// 이미 규격화된 `AppErrorResponse`를 그대로 래핑하는 변형.
    #[error(transparent)]
    Structured(#[from] AppErrorResponse),

    /// 파일 시스템 또는 입출력 작업 중 발생한 오류.
    #[error("[SYSTEM_ERROR_{detail}] {message} (trace_id: {trace_id})")]
    Io {
        /// 정규화된 상세 원인 토큰.
        detail: String,
        /// 사용자 안내 메시지.
        message: String,
        /// 정규화된 추적 ID.
        trace_id: String,
        /// 원본 `std::io::Error`.
        #[source]
        source: std::io::Error,
    },

    /// SQLite 데이터베이스 쿼리 또는 연결 중 발생한 오류.
    #[error("[DB_ERROR_{detail}] {message} (trace_id: {trace_id})")]
    Database {
        /// 정규화된 상세 원인 토큰.
        detail: String,
        /// 사용자 안내 메시지.
        message: String,
        /// 정규화된 추적 ID.
        trace_id: String,
        /// 원본 `rusqlite::Error`.
        #[source]
        source: rusqlite::Error,
    },

    /// 입력값 유효성 검증 실패 오류(`FIELD` UX 태그에 매핑).
    #[error("[SYSTEM_FIELD_{detail}] {message} (trace_id: {trace_id})")]
    Validation {
        /// 정규화된 상세 원인 토큰.
        detail: String,
        /// 사용자 안내 메시지.
        message: String,
        /// 정규화된 추적 ID.
        trace_id: String,
    },

    /// 복구 불가능한 내부 시스템 치명적 오류(`FATAL` UX 태그에 매핑).
    #[error("[SYSTEM_FATAL_{detail}] {message} (trace_id: {trace_id})")]
    Internal {
        /// 정규화된 상세 원인 토큰.
        detail: String,
        /// 사용자 안내 메시지.
        message: String,
        /// 정규화된 추적 ID.
        trace_id: String,
    },
}

#[allow(dead_code)] // Task 02~08 서비스/리포지토리/컨트롤러 오류 변환 경로에서 사용 예정
impl AppError {
    /// 입출력(`std::io::Error`) 에러를 감싸는 `AppError::Io` 변형을 생성합니다.
    ///
    /// - 목적: 생성 시점에 `detail`과 `trace_id`를 정규화하여 `Display`와 `Serialize` 출력이 완전히 일치하도록 합니다.
    /// - 입력/인자: `detail` - 상세 원인, `message` - 안내 메시지, `trace_id` - 추적 ID, `source` - 원본 `std::io::Error`
    /// - 반환값: 정규화된 `AppError::Io`
    /// - 에러: 없음
    pub fn io(
        detail: impl AsRef<str>,
        message: impl Into<String>,
        trace_id: impl AsRef<str>,
        source: std::io::Error,
    ) -> Self {
        Self::Io {
            detail: normalize_detail(detail.as_ref()),
            message: message.into(),
            trace_id: trace_util::normalize_or_generate_trace_id(trace_id.as_ref()),
            source,
        }
    }

    /// 데이터베이스(`rusqlite::Error`) 에러를 감싸는 `AppError::Database` 변형을 생성합니다.
    ///
    /// - 목적: 생성 시점에 `detail`과 `trace_id`를 정규화하여 `Display`와 `Serialize` 출력이 완전히 일치하도록 합니다.
    /// - 입력/인자: `detail` - 상세 원인, `message` - 안내 메시지, `trace_id` - 추적 ID, `source` - 원본 `rusqlite::Error`
    /// - 반환값: 정규화된 `AppError::Database`
    /// - 에러: 없음
    pub fn database(
        detail: impl AsRef<str>,
        message: impl Into<String>,
        trace_id: impl AsRef<str>,
        source: rusqlite::Error,
    ) -> Self {
        Self::Database {
            detail: normalize_detail(detail.as_ref()),
            message: message.into(),
            trace_id: trace_util::normalize_or_generate_trace_id(trace_id.as_ref()),
            source,
        }
    }

    /// 입력 검증 실패를 나타내는 `AppError::Validation` 변형을 생성합니다.
    ///
    /// - 목적: 폼 필드 검증 실패 시 생성 시점에 `detail`과 `trace_id`를 정규화합니다.
    /// - 입력/인자: `detail` - 상세 원인, `message` - 안내 메시지, `trace_id` - 추적 ID
    /// - 반환값: 정규화된 `AppError::Validation`
    /// - 에러: 없음
    pub fn validation(
        detail: impl AsRef<str>,
        message: impl Into<String>,
        trace_id: impl AsRef<str>,
    ) -> Self {
        Self::Validation {
            detail: normalize_detail(detail.as_ref()),
            message: message.into(),
            trace_id: trace_util::normalize_or_generate_trace_id(trace_id.as_ref()),
        }
    }

    /// 치명적 내부 오류를 나타내는 `AppError::Internal` 변형을 생성합니다.
    ///
    /// - 목적: 복구 불가능한 내부 장애 발생 시 생성 시점에 `detail`과 `trace_id`를 정규화합니다.
    /// - 입력/인자: `detail` - 상세 원인, `message` - 안내 메시지, `trace_id` - 추적 ID
    /// - 반환값: 정규화된 `AppError::Internal`
    /// - 에러: 없음
    pub fn internal(
        detail: impl AsRef<str>,
        message: impl Into<String>,
        trace_id: impl AsRef<str>,
    ) -> Self {
        Self::Internal {
            detail: normalize_detail(detail.as_ref()),
            message: message.into(),
            trace_id: trace_util::normalize_or_generate_trace_id(trace_id.as_ref()),
        }
    }

    /// `rusqlite::Error`로부터 추적 ID가 포함된 `AppError::Database`를 생성하는 명시적 헬퍼입니다.
    ///
    /// - 목적: 리포지토리 계층에서 SQLite 오류를 문맥 메시지 및 `trace_id`와 함께 손쉽게 변환합니다.
    /// - 입력/인자: `detail` - 상세 원인, `message` - 안내 메시지, `trace_id` - 추적 ID, `err` - 원본 `rusqlite::Error`
    /// - 반환값: 정규화된 `AppError::Database`
    /// - 에러: 없음
    pub fn from_rusqlite(
        detail: impl Into<String>,
        message: impl Into<String>,
        trace_id: impl AsRef<str>,
        err: rusqlite::Error,
    ) -> Self {
        let detail_str = detail.into();
        Self::database(detail_str, message, trace_id, err)
    }

    /// 현재 `AppError` 변형을 표준 프론트엔드 직렬화 구조체 `AppErrorResponse`로 변환합니다.
    ///
    /// - 목적: IPC 및 HTTP 경계에서 내부 원인(`#[source]`) 노출 없이 규격화된 JSON 에러 응답을 생성합니다.
    /// - 입력/인자: `&self` - `AppError` 참조
    /// - 반환값: 규격화된 `AppErrorResponse`
    /// - 에러: 없음
    pub fn to_response(&self) -> AppErrorResponse {
        match self {
            Self::Structured(resp) => resp.clone(),
            Self::Io {
                detail,
                message,
                trace_id,
                ..
            } => AppErrorResponse::new(AppDomain::System, UxTag::Error, detail, message, trace_id),
            Self::Database {
                detail,
                message,
                trace_id,
                ..
            } => AppErrorResponse::new(AppDomain::Db, UxTag::Error, detail, message, trace_id),
            Self::Validation {
                detail,
                message,
                trace_id,
            } => AppErrorResponse::new(AppDomain::System, UxTag::Field, detail, message, trace_id),
            Self::Internal {
                detail,
                message,
                trace_id,
            } => AppErrorResponse::new(AppDomain::System, UxTag::Fatal, detail, message, trace_id),
        }
    }
}

impl From<AppError> for AppErrorResponse {
    /// `AppError` 소유권을 소비해 `AppErrorResponse`로 변환합니다.
    ///
    /// - 목적: `?` 연산자 및 `map_err(AppErrorResponse::from)` 변환을 지원합니다.
    /// - 입력/인자: `err` - 변환할 `AppError`
    /// - 반환값: 변환된 `AppErrorResponse`
    /// - 에러: 없음
    fn from(err: AppError) -> Self {
        err.to_response()
    }
}

impl From<rusqlite::Error> for AppError {
    /// `rusqlite::Error`를 새 UUID v4 `trace_id`가 포함된 `AppError::Database`로 자동 변환합니다.
    ///
    /// - 목적: `trace_id`를 직접 전달할 수 없는 `?` 전파 경로에서도 유효한 추적 ID가 즉시 발급되도록 보장합니다.
    /// - 입력/인자: `err` - 원본 `rusqlite::Error`
    /// - 반환값: 정규화된 `AppError::Database`
    /// - 에러: 없음
    fn from(err: rusqlite::Error) -> Self {
        let generated_trace_id = trace_util::generate_trace_id();
        Self::database(
            "QUERY_FAILED",
            format!("데이터베이스 처리 중 오류가 발생했습니다: {err}"),
            generated_trace_id,
            err,
        )
    }
}

impl Serialize for AppError {
    /// `AppError` 직렬화를 `AppErrorResponse` 직렬화에 위임합니다.
    ///
    /// - 목적: Tauri 커맨드가 `Result<T, AppError>`를 직접 반환해도 `{ code, message, trace_id }` JSON으로 안전하게 직렬화되도록 합니다.
    /// - 입력/인자: `serializer` - `serde` 직렬화기
    /// - 반환값: 직렬화 성공 시 `Ok(S::Ok)`
    /// - 에러: 직렬화기 오류 시 `Err(S::Error)`
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.to_response().serialize(serializer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `AppErrorResponse::new`가 표준 코드 `[도메인]_[UX태그]_[상세원인]`과 `trace_id`를 정확히 생성하는지 검증합니다.
    ///
    /// - 목적: `DB` + `ERROR` + `CONNECTION_FAILED` 조합이 `DB_ERROR_CONNECTION_FAILED`로 생성됨을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 검증 단언 실패 시 패닉
    #[test]
    fn test_app_error_response_new_builds_standard_code() {
        let trace_id = "11111111-2222-4333-8444-555555555555";
        let resp = AppErrorResponse::new(
            AppDomain::Db,
            UxTag::Error,
            "CONNECTION_FAILED",
            "DB 연결 실패",
            trace_id,
        );

        assert_eq!(resp.code, "DB_ERROR_CONNECTION_FAILED");
        assert_eq!(resp.message, "DB 연결 실패");
        assert_eq!(resp.trace_id, trace_id);
    }

    /// 공백, 하이픈, 소문자, 비ASCII 문자, 빈 문자열 등 지저분한 상세 원인 입력이 올바르게 정규화되는지 검증합니다.
    ///
    /// - 목적: 에러 코드 상세 원인 토큰이 항상 `[A-Z0-9_]` 규격 또는 `"UNKNOWN"`으로 수렴함을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 검증 단언 실패 시 패닉
    #[test]
    fn test_build_error_code_normalizes_messy_details() {
        assert_eq!(
            build_error_code(AppDomain::Crawl, UxTag::Warn, "  rate-limit   exceeded! "),
            "CRAWL_WARN_RATE_LIMIT_EXCEEDED"
        );
        assert_eq!(
            build_error_code(AppDomain::Profile, UxTag::Field, "한글 invalid-email 01"),
            "PROFILE_FIELD_INVALID_EMAIL_01"
        );
        assert_eq!(
            build_error_code(AppDomain::Job, UxTag::Alert, "한글만있는상세원인"),
            "JOB_ALERT_UNKNOWN"
        );
        assert_eq!(
            build_error_code(AppDomain::Auth, UxTag::Confirm, "   ---___   "),
            "AUTH_CONFIRM_UNKNOWN"
        );
    }

    /// 빈 문자열이나 공백만 있는 `trace_id` 전달 시 유효한 36자리 UUID v4가 자동 생성되는지 검증합니다.
    ///
    /// - 목적: `AppErrorResponse::new`의 `trace_id` 누락 방어 계약을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 검증 단언 실패 시 패닉
    #[test]
    fn test_app_error_response_auto_generates_trace_id_when_empty() {
        let resp_empty = AppErrorResponse::new(
            AppDomain::System,
            UxTag::Fatal,
            "INIT_FAILED",
            "초기화 실패",
            "",
        );
        let resp_blank = AppErrorResponse::new(
            AppDomain::System,
            UxTag::Fatal,
            "INIT_FAILED",
            "초기화 실패",
            "   \t ",
        );

        assert_eq!(resp_empty.trace_id.len(), 36);
        assert_eq!(resp_blank.trace_id.len(), 36);
        let parsed_empty = uuid::Uuid::parse_str(&resp_empty.trace_id)
            .expect("자동 생성된 trace_id는 유효한 UUID여야 합니다");
        let parsed_blank = uuid::Uuid::parse_str(&resp_blank.trace_id)
            .expect("공백 대체 trace_id는 유효한 UUID여야 합니다");
        assert_eq!(parsed_empty.get_version(), Some(uuid::Version::Random));
        assert_eq!(parsed_blank.get_version(), Some(uuid::Version::Random));
    }

    /// `AppError`의 `Display`, `to_response()`, JSON 직렬화가 동일한 정규화 `trace_id`와 코드 구조를 유지하는지 검증합니다.
    ///
    /// - 목적: 생성 시점 `trace_id` 정규화가 `thiserror` 포맷과 `serde` 직렬화 모두에 일관되게 반영됨을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 검증 단언 실패 시 패닉
    #[test]
    fn test_app_error_conversion_display_and_serialization_consistency() {
        let db_err = AppError::from_rusqlite(
            "sqlite busy",
            "데이터베이스가 일시적으로 잠겨 있습니다.",
            "",
            rusqlite::Error::InvalidQuery,
        );

        let display_text = db_err.to_string();
        let response = db_err.to_response();
        let serialized: serde_json::Value =
            serde_json::to_value(&db_err).expect("AppError JSON 직렬화에 성공해야 합니다");

        assert_eq!(response.code, "DB_ERROR_SQLITE_BUSY");
        assert_eq!(response.trace_id.len(), 36);
        assert!(display_text.contains(&response.code));
        assert!(display_text.contains(&response.trace_id));
        assert_eq!(serialized["code"], "DB_ERROR_SQLITE_BUSY");
        assert_eq!(serialized["message"], "데이터베이스가 일시적으로 잠겨 있습니다.");
        assert_eq!(serialized["trace_id"], response.trace_id);

        // From<rusqlite::Error> 자동 변환 경로도 유효한 UUID v4 trace_id를 발급해야 합니다.
        let auto_err = AppError::from(rusqlite::Error::InvalidQuery);
        let auto_resp = AppErrorResponse::from(auto_err);
        assert_eq!(auto_resp.code, "DB_ERROR_QUERY_FAILED");
        assert_eq!(auto_resp.trace_id.len(), 36);
    }

    /// 정의되지 않은 도메인 및 UX 태그 문자열이 역직렬화 및 열거형 제약에 의해 차단되는지 검증합니다.
    ///
    /// - 목적: `AppDomain`과 `UxTag`가 컴파일 타임 타입 제약뿐 아니라 런타임 역직렬화에서도 잘못된 토큰을 거부함을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 검증 단언 실패 시 패닉
    #[test]
    fn test_enum_safety_rejects_undefined_domain_and_ux_tag() {
        assert!(serde_json::from_str::<UxTag>("\"INVALID\"").is_err());
        assert!(serde_json::from_str::<AppDomain>("\"UNKNOWN\"").is_err());
        assert_eq!(
            serde_json::from_str::<UxTag>("\"FATAL\"").ok(),
            Some(UxTag::Fatal)
        );
        assert_eq!(
            serde_json::from_str::<AppDomain>("\"DB\"").ok(),
            Some(AppDomain::Db)
        );
    }

    /// `build_error_code`의 경계 입력(`"한글만"`, 연속 하이픈/기호/공백 혼합) 및 모든 `AppError` 변형의 일관성을 검증합니다.
    ///
    /// - 목적: 비ASCII 전용 입력이 `UNKNOWN`으로 안전하게 폴백되고, `Io`/`Database`/`Validation`/`Internal`/`Structured` 변형의 `Display`와 JSON 직렬화가 동일한 `code`·`trace_id`를 유지함을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 검증 단언 실패 시 패닉
    #[test]
    fn test_error_code_boundary_and_all_app_error_variants_consistency() {
        assert_eq!(
            build_error_code(AppDomain::System, UxTag::Error, "한글만"),
            "SYSTEM_ERROR_UNKNOWN"
        );
        assert_eq!(
            build_error_code(AppDomain::Crawl, UxTag::Error, "  conn--failed!! 404 "),
            "CRAWL_ERROR_CONN_FAILED_404"
        );

        let variants = vec![
            (
                AppError::io(
                    "  disk--full!! ",
                    "디스크 공간이 부족합니다.",
                    "  ",
                    std::io::Error::other("disk full"),
                ),
                "SYSTEM_ERROR_DISK_FULL",
            ),
            (
                AppError::database(
                    "lock--timeout",
                    "DB 잠금 시간이 초과되었습니다.",
                    "trace-db-1",
                    rusqlite::Error::InvalidQuery,
                ),
                "DB_ERROR_LOCK_TIMEOUT",
            ),
            (
                AppError::validation("한글만", "필수 입력값이 누락되었습니다.", ""),
                "SYSTEM_FIELD_UNKNOWN",
            ),
            (
                AppError::internal("panic--state!", "내부 상태 오류가 발생했습니다.", "trace-int-2"),
                "SYSTEM_FATAL_PANIC_STATE",
            ),
            (
                AppError::Structured(AppErrorResponse::new(
                    AppDomain::Auth,
                    UxTag::Alert,
                    "session expired",
                    "세션이 만료되었습니다.",
                    "",
                )),
                "AUTH_ALERT_SESSION_EXPIRED",
            ),
        ];

        for (err, expected_code) in variants {
            let display = err.to_string();
            let resp = err.to_response();
            let json = serde_json::to_value(&err).expect("AppError 직렬화 실패");

            assert_eq!(resp.code, expected_code);
            assert!(!resp.trace_id.trim().is_empty());
            assert!(
                display.contains(&resp.code),
                "Display({display})에 code({})가 포함되어야 합니다",
                resp.code
            );
            assert!(
                display.contains(&resp.trace_id),
                "Display({display})에 trace_id({})가 포함되어야 합니다",
                resp.trace_id
            );
            assert_eq!(json["code"], resp.code);
            assert_eq!(json["message"], resp.message);
            assert_eq!(json["trace_id"], resp.trace_id);
        }
    }

    /// Task 05에서 추가된 `Filter`·`Rank` 도메인 및 표준 에러/경고 코드 생성과 JSON 역직렬화를 검증합니다.
    ///
    /// - 목적: `FILTER_WARN_ALL_DROPPED`, `RANK_WARN_EMPTY_INPUT`, `RANK_ERROR_CALCULATION`, `PROFILE_FIELD_NOT_FOUND` 코드가 규격대로 조립됨을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 검증 단언 실패 시 패닉
    #[test]
    fn test_task05_filter_and_rank_domain_error_codes() {
        assert_eq!(
            build_error_code(AppDomain::Filter, UxTag::Warn, "ALL_DROPPED"),
            "FILTER_WARN_ALL_DROPPED"
        );
        assert_eq!(
            build_error_code(AppDomain::Rank, UxTag::Warn, "EMPTY_INPUT"),
            "RANK_WARN_EMPTY_INPUT"
        );
        assert_eq!(
            build_error_code(AppDomain::Rank, UxTag::Error, "CALCULATION"),
            "RANK_ERROR_CALCULATION"
        );
        assert_eq!(
            build_error_code(AppDomain::Profile, UxTag::Field, "NOT_FOUND"),
            "PROFILE_FIELD_NOT_FOUND"
        );

        let calc_resp = AppErrorResponse::new(
            AppDomain::Rank,
            UxTag::Error,
            "CALCULATION",
            "RRF 점수 계산 중 비정상 수치가 감지되었습니다.",
            "trace-rank-01",
        );
        assert_eq!(calc_resp.code, "RANK_ERROR_CALCULATION");
        assert_eq!(calc_resp.trace_id, "trace-rank-01");

        assert_eq!(
            serde_json::from_str::<AppDomain>("\"FILTER\"").ok(),
            Some(AppDomain::Filter)
        );
        assert_eq!(
            serde_json::from_str::<AppDomain>("\"RANK\"").ok(),
            Some(AppDomain::Rank)
        );
    }

    /// Task 06에서 추가된 `Llm` 도메인 및 표준 에러/경고 코드 생성과 JSON 직렬화·역직렬화를 검증합니다.
    ///
    /// - 목적: `LLM_WARN_API_KEY_MISSING`, `LLM_WARN_UNAUTHORIZED`, `LLM_WARN_RATE_LIMIT`, `LLM_ERROR_NETWORK`, `LLM_WARN_PARSE_FAILED` 코드 생성 및 `"LLM"` JSON 왕복을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 검증 단언 실패 시 패닉
    #[test]
    fn test_task06_llm_domain_error_codes_and_serde_roundtrip() {
        assert_eq!(
            build_error_code(AppDomain::Llm, UxTag::Warn, "API_KEY_MISSING"),
            "LLM_WARN_API_KEY_MISSING"
        );
        assert_eq!(
            build_error_code(AppDomain::Llm, UxTag::Warn, "UNAUTHORIZED"),
            "LLM_WARN_UNAUTHORIZED"
        );
        assert_eq!(
            build_error_code(AppDomain::Llm, UxTag::Warn, "RATE_LIMIT"),
            "LLM_WARN_RATE_LIMIT"
        );
        assert_eq!(
            build_error_code(AppDomain::Llm, UxTag::Error, "NETWORK"),
            "LLM_ERROR_NETWORK"
        );
        assert_eq!(
            build_error_code(AppDomain::Llm, UxTag::Warn, "PARSE_FAILED"),
            "LLM_WARN_PARSE_FAILED"
        );

        let resp = AppErrorResponse::new(
            AppDomain::Llm,
            UxTag::Warn,
            "RATE_LIMIT",
            "Gemini API 요청 한도를 초과했습니다.",
            "trace-llm-01",
        );
        assert_eq!(resp.code, "LLM_WARN_RATE_LIMIT");
        assert_eq!(resp.trace_id, "trace-llm-01");

        let serialized = serde_json::to_string(&AppDomain::Llm)
            .expect("AppDomain::Llm 직렬화에 성공해야 합니다");
        assert_eq!(serialized, "\"LLM\"");
        assert_eq!(
            serde_json::from_str::<AppDomain>(&serialized).ok(),
            Some(AppDomain::Llm)
        );
        assert!(serde_json::from_str::<AppDomain>("\"GEMINI\"").is_err());
    }

    /// Task 07에서 추가된 `Session`·`Axum` 도메인 및 표준 에러/경고 코드 생성과 JSON 직렬화·역직렬화를 검증합니다.
    ///
    /// - 목적: `SESSION_WARN_NOT_FOUND`, `SESSION_ERROR_UPDATE_FAILED`, `AXUM_ERROR_BIND` 코드 생성 및 `"SESSION"`·`"AXUM"` JSON 왕복을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 검증 단언 실패 시 패닉
    #[test]
    fn test_task07_session_and_axum_domain_error_codes_and_serde_roundtrip() {
        assert_eq!(
            build_error_code(AppDomain::Session, UxTag::Warn, "NOT_FOUND"),
            "SESSION_WARN_NOT_FOUND"
        );
        assert_eq!(
            build_error_code(AppDomain::Session, UxTag::Error, "UPDATE_FAILED"),
            "SESSION_ERROR_UPDATE_FAILED"
        );
        assert_eq!(
            build_error_code(AppDomain::Axum, UxTag::Error, "BIND"),
            "AXUM_ERROR_BIND"
        );

        let session_resp = AppErrorResponse::new(
            AppDomain::Session,
            UxTag::Error,
            "UPDATE_FAILED",
            "지원 완료 상태 DB 반영에 실패했습니다.",
            "trace-session-01",
        );
        assert_eq!(session_resp.code, "SESSION_ERROR_UPDATE_FAILED");
        assert_eq!(session_resp.trace_id, "trace-session-01");

        let axum_resp = AppErrorResponse::new(
            AppDomain::Axum,
            UxTag::Error,
            "BIND",
            "로컬 Axum 서버 포트 바인딩에 실패했습니다.",
            "trace-axum-01",
        );
        assert_eq!(axum_resp.code, "AXUM_ERROR_BIND");
        assert_eq!(axum_resp.trace_id, "trace-axum-01");

        let session_json = serde_json::to_string(&AppDomain::Session)
            .expect("AppDomain::Session 직렬화에 성공해야 합니다");
        assert_eq!(session_json, "\"SESSION\"");
        assert_eq!(
            serde_json::from_str::<AppDomain>(&session_json).ok(),
            Some(AppDomain::Session)
        );

        let axum_json = serde_json::to_string(&AppDomain::Axum)
            .expect("AppDomain::Axum 직렬화에 성공해야 합니다");
        assert_eq!(axum_json, "\"AXUM\"");
        assert_eq!(
            serde_json::from_str::<AppDomain>(&axum_json).ok(),
            Some(AppDomain::Axum)
        );
    }
}
