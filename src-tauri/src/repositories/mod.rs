//! SQLite 데이터베이스 영속화, 연결 풀 관리 및 공통 리포지토리 보조 유틸리티 모듈.
//! `profile_repository`, `settings_repository` 등 테이블별 CRUD 리포지토리와
//! 스레드 안전한 `DbPool` 생명주기·에러 변환·JSON 직렬화·SQL `DEBUG` 로깅 헬퍼를 제공합니다.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::utils::db_initializer;
use crate::utils::error_util::{AppDomain, AppError, AppErrorResponse, UxTag};
use crate::utils::trace_util;

/// 수집된 채용 공고 Upsert 및 조건 조회 리포지토리 모듈.
pub mod job_repository;
/// 직무 프로필 CRUD 리포지토리 모듈.
pub mod profile_repository;
/// 앱 전역 설정 단일 행 CRUD 리포지토리 모듈.
pub mod settings_repository;

#[allow(unused_imports)] // Task 03~08 서비스·컨트롤러 계층에서 사용 예정
pub use job_repository::{BatchUpsertOutcome, JobRepository};
#[allow(unused_imports)] // Task 05~08 서비스·컨트롤러 계층에서 사용 예정
pub use profile_repository::ProfileRepository;
#[allow(unused_imports)] // Task 05~08 서비스·컨트롤러 계층에서 사용 예정
pub use settings_repository::SettingsRepository;

/// 스레드 안전한 SQLite 연결 풀 타입.
#[allow(dead_code)] // Task 03~08 크롤링·서비스·Tauri 상태 관리 계층에서 사용 예정
pub type DbPool = Arc<Mutex<rusqlite::Connection>>;

/// 파일 기반 SQLite 데이터베이스를 열고 초기 스키마 마이그레이션을 수행한 뒤 연결 풀을 반환합니다.
///
/// - 목적: 지정된 경로의 부모 디렉터리를 보장하고 WAL·외래키 설정 및 코어 테이블 DDL을 초기화합니다.
/// - 입력/인자: `db_path` - SQLite 데이터베이스 파일 경로, `trace_id` - 분산 추적 식별자
/// - 반환값: 초기화가 완료된 스레드 안전 `DbPool`
/// - 에러: 디렉터리 생성 또는 연결 열기 실패 시 `DB_ERROR_CONNECTION_FAILED`, 마이그레이션 실패 시 `DB_FATAL_MIGRATION_FAILED`
#[allow(dead_code)] // Milestone 3 `main.rs` 런타임 초기화 및 후속 계층에서 사용 예정
#[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
#[tracing::instrument(skip(db_path, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
pub fn open_pool(db_path: &Path, trace_id: &str) -> Result<DbPool, AppError> {
    // 빈 문자열이나 공백 trace_id 전달 시에도 스팬과 에러 응답에 유효한 UUID v4를 기록합니다.
    let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
    tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

    if let Some(parent) = db_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|err| {
                AppError::Structured(AppErrorResponse::new(
                    AppDomain::Db,
                    UxTag::Error,
                    "CONNECTION_FAILED",
                    format!("SQLite 데이터 디렉터리 생성에 실패했습니다: {err}"),
                    resolved_trace_id.as_str(),
                ))
            })?;
        }
    }

    let conn = rusqlite::Connection::open(db_path).map_err(|err| {
        AppError::database(
            "CONNECTION_FAILED",
            format!("SQLite 데이터베이스 연결에 실패했습니다: {err}"),
            resolved_trace_id.as_str(),
            err,
        )
    })?;

    db_initializer::initialize_database(&conn, &resolved_trace_id)?;
    Ok(Arc::new(Mutex::new(conn)))
}

/// 인메모리(`:memory:`) SQLite 데이터베이스를 열고 초기 스키마 마이그레이션을 수행한 뒤 연결 풀을 반환합니다.
///
/// - 목적: 단위 테스트 및 임시 인메모리 세션에서 파일 I/O 없이 동일한 DDL 스키마를 사용하도록 지원합니다.
/// - 입력/인자: `trace_id` - 분산 추적 식별자
/// - 반환값: 초기화가 완료된 인메모리 `DbPool`
/// - 에러: 인메모리 연결 열기 실패 시 `DB_ERROR_CONNECTION_FAILED`, 마이그레이션 실패 시 `DB_FATAL_MIGRATION_FAILED`
#[allow(dead_code)] // 테스트 및 향후 인메모리 세션/검증 경로에서 사용 예정
#[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
#[tracing::instrument(skip(trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
pub fn open_in_memory_pool(trace_id: &str) -> Result<DbPool, AppError> {
    let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
    tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

    let conn = rusqlite::Connection::open_in_memory().map_err(|err| {
        AppError::database(
            "CONNECTION_FAILED",
            format!("인메모리 SQLite 연결 열기에 실패했습니다: {err}"),
            resolved_trace_id.as_str(),
            err,
        )
    })?;

    db_initializer::initialize_database(&conn, &resolved_trace_id)?;
    Ok(Arc::new(Mutex::new(conn)))
}

/// `DbPool` 내부 `Mutex<Connection>` 잠금을 안전하게 획득합니다.
///
/// - 목적: 뮤텍스 포이즈닝 발생 시 패닉 대신 표준 에러 코드 `DB_ERROR_CONNECTION_FAILED`로 변환합니다.
/// - 입력/인자: `conn` - 공유 SQLite 연결 풀 참조, `trace_id` - 정규화된 추적 식별자
/// - 반환값: `MutexGuard<rusqlite::Connection>`
/// - 에러: 락 포이즈닝 시 `DB_ERROR_CONNECTION_FAILED`
#[allow(dead_code)] // Task 02~08 리포지토리 쿼리 실행 경로에서 사용 예정
#[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
pub(crate) fn lock_conn<'a>(
    conn: &'a DbPool,
    trace_id: &str,
) -> Result<MutexGuard<'a, rusqlite::Connection>, AppError> {
    conn.lock().map_err(|err| {
        AppError::Structured(AppErrorResponse::new(
            AppDomain::Db,
            UxTag::Error,
            "CONNECTION_FAILED",
            format!("SQLite 연결 풀 락 획득에 실패했습니다: {err}"),
            trace_id,
        ))
    })
}

/// 대상 레코드가 존재하지 않을 때 사용하는 `DB_WARN_NOT_FOUND` 에러를 생성합니다.
///
/// - 목적: 조회 또는 수정/삭제 대상 부재 시 일관된 경고 태그와 추적 ID를 반환합니다.
/// - 입력/인자: `message` - 사용자/로그용 한글 안내 메시지, `trace_id` - 추적 식별자
/// - 반환값: `DB_WARN_NOT_FOUND` 코드의 `AppError::Structured`
/// - 에러: 없음
#[allow(dead_code)] // Task 02~08 리포지토리 계층에서 사용 예정
pub(crate) fn db_not_found(message: impl Into<String>, trace_id: &str) -> AppError {
    AppError::Structured(AppErrorResponse::new(
        AppDomain::Db,
        UxTag::Warn,
        "NOT_FOUND",
        message,
        trace_id,
    ))
}

/// `rusqlite::Error`를 `DB_ERROR_QUERY_FAILED` 에러로 변환합니다.
///
/// - 목적: SQL 준비, 바인딩, 실행, 행 매핑 실패 시 원본 SQLite 오류와 문맥 메시지를 캡슐화합니다.
/// - 입력/인자: `message` - 한글 오류 설명, `trace_id` - 추적 식별자, `err` - 원본 `rusqlite::Error`
/// - 반환값: `DB_ERROR_QUERY_FAILED` 코드의 `AppError::Database`
/// - 에러: 없음
#[allow(dead_code)] // Task 02~08 리포지토리 계층에서 사용 예정
pub(crate) fn db_query_error(
    message: impl Into<String>,
    trace_id: &str,
    err: rusqlite::Error,
) -> AppError {
    AppError::database("QUERY_FAILED", message, trace_id, err)
}

/// SQL 실행 전 파라미터 검증 실패(예: 허용되지 않은 정렬 키)를 `DB_ERROR_QUERY_FAILED`로 생성합니다.
///
/// - 목적: SQL 인젝션 방어용 화이트리스트 검증 실패를 표준 DB 쿼리 에러 코드로 보고합니다.
/// - 입력/인자: `message` - 한글 오류 설명, `trace_id` - 추적 식별자
/// - 반환값: `DB_ERROR_QUERY_FAILED` 코드의 `AppError::Structured`
/// - 에러: 없음
#[allow(dead_code)] // Milestone 3 `JobRepository::get_job_postings` 정렬 키 검증에서 사용 예정
pub(crate) fn db_query_validation_error(message: impl Into<String>, trace_id: &str) -> AppError {
    AppError::Structured(AppErrorResponse::new(
        AppDomain::Db,
        UxTag::Error,
        "QUERY_FAILED",
        message,
        trace_id,
    ))
}

/// JSON 컬럼 직렬화/역직렬화 또는 열거형 파싱 실패를 `DB_ERROR_DESERIALIZE_FAILED`로 생성합니다.
///
/// - 목적: 손상된 JSON 문자열이나 알 수 없는 상태 토큰을 일관된 에러 코드로 반환합니다.
/// - 입력/인자: `message` - 한글 오류 설명, `trace_id` - 추적 식별자
/// - 반환값: `DB_ERROR_DESERIALIZE_FAILED` 코드의 `AppError::Structured`
/// - 에러: 없음
#[allow(dead_code)] // Task 02~08 리포지토리 계층에서 사용 예정
pub(crate) fn db_deserialize_error(message: impl Into<String>, trace_id: &str) -> AppError {
    AppError::Structured(AppErrorResponse::new(
        AppDomain::Db,
        UxTag::Error,
        "DESERIALIZE_FAILED",
        message,
        trace_id,
    ))
}

/// 문자열 슬라이스(`&[String]`)를 SQLite 저장용 JSON 배열 문자열로 직렬화합니다.
///
/// - 목적: `tech_tags`, `search_keywords`, `blacklist_keywords`, `preferred_locations` 컬럼 저장 형식을 통일합니다.
/// - 입력/인자: `values` - 문자열 배열 슬라이스, `field_name` - 오류 문맥용 컬럼 이름, `trace_id` - 추적 식별자
/// - 반환값: JSON 배열 문자열
/// - 에러: `serde_json` 직렬화 실패 시 `DB_ERROR_DESERIALIZE_FAILED`
#[allow(dead_code)] // Task 02~08 리포지토리 계층에서 사용 예정
#[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
pub(crate) fn serialize_string_vec(
    values: &[String],
    field_name: &str,
    trace_id: &str,
) -> Result<String, AppError> {
    serde_json::to_string(values).map_err(|err| {
        db_deserialize_error(
            format!("JSON 컬럼({field_name}) 직렬화에 실패했습니다: {err}"),
            trace_id,
        )
    })
}

/// SQLite JSON `TEXT` 컬럼 값을 `Vec<String>`으로 역직렬화합니다.
///
/// - 목적: `NULL` 허용 컬럼은 빈 벡터로 안전하게 복원하고, 손상된 JSON 문자열은 명확한 에러 코드로 차단합니다.
/// - 입력/인자: `raw` - DB에서 읽은 선택적 문자열, `field_name` - 오류 문맥용 컬럼 이름, `trace_id` - 추적 식별자
/// - 반환값: 파싱된 `Vec<String>`
/// - 에러: JSON 구문 또는 타입 불일치 시 `DB_ERROR_DESERIALIZE_FAILED`
#[allow(dead_code)] // Task 02~08 리포지토리 계층에서 사용 예정
#[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
pub(crate) fn deserialize_string_vec(
    raw: Option<String>,
    field_name: &str,
    trace_id: &str,
) -> Result<Vec<String>, AppError> {
    let Some(text) = raw else {
        // nullable JSON 컬럼(예: job_postings.tech_tags)이 SQL NULL일 경우 빈 배열로 간주합니다.
        return Ok(Vec::new());
    };

    serde_json::from_str::<Vec<String>>(&text).map_err(|err| {
        db_deserialize_error(
            format!("JSON 컬럼({field_name}) 역직렬화에 실패했습니다: {err}"),
            trace_id,
        )
    })
}

/// SQL 실행 직전 원본 SQL 전문과 마스킹 없는 바인딩 파라미터를 `DEBUG` 레벨(`target: "db::query"`)로 출력합니다.
///
/// - 목적: 로컬 데스크톱 환경에서 모든 DB 쿼리와 바인딩 인자를 `trace_id` 기준으로 추적할 수 있도록 보장합니다.
/// - 입력/인자: `trace_id` - 정규화된 추적 식별자, `sql` - 실행할 SQL 문자열, `params` - 디버그 출력 가능한 바인딩 인자 슬라이스
/// - 반환값: 없음 (`()` 반환)
/// - 에러: 없음
#[allow(dead_code)] // Task 02~08 리포지토리 계층에서 사용 예정
pub(crate) fn log_sql(trace_id: &str, sql: &str, params: &[&dyn std::fmt::Debug]) {
    tracing::debug!(
        target: "db::query",
        trace_id = %trace_id,
        sql = %sql,
        params = ?params,
        "Executing SQL"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `open_pool`이 존재하지 않는 중첩 부모 디렉터리를 자동 생성하고 파일 SQLite DB를 정상 초기화하는지 검증합니다.
    ///
    /// - 목적: 애플리케이션 첫 실행 시 데이터 폴더가 없어도 `open_pool`이 디렉터리 생성 및 DDL 마이그레이션을 완료함을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_open_pool_creates_parent_directory_and_initializes_database() {
        let unique_dir = std::env::temp_dir().join(format!(
            "jobpilot_pool_test_{}",
            trace_util::generate_trace_id()
        ));
        let db_path = unique_dir.join("nested").join("jobpilot_test.db");

        let pool = open_pool(&db_path, "").expect("파일 기반 DB 풀 생성은 성공해야 합니다");
        assert!(db_path.exists(), "SQLite 파일이 생성되어야 합니다");

        let guard = lock_conn(&pool, "test-open-pool").expect("락 획득 성공");
        let count: i64 = guard
            .query_row("SELECT COUNT(*) FROM app_settings WHERE id = 1", [], |row| {
                row.get(0)
            })
            .expect("app_settings 시드 조회 실패");
        assert_eq!(count, 1);

        drop(guard);
        drop(pool);
        let _ = std::fs::remove_dir_all(&unique_dir);
    }

    /// `open_in_memory_pool`이 빈 `trace_id`에서도 인메모리 DB를 초기화하고 손상된 JSON 역직렬화 시 `DB_ERROR_DESERIALIZE_FAILED`를 반환하는지 검증합니다.
    ///
    /// - 목적: 인메모리 풀 생성 및 JSON 보조 헬퍼의 `NULL`/손상 JSON 처리 계약을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_open_in_memory_pool_and_json_helpers() {
        let pool = open_in_memory_pool("   ").expect("인메모리 DB 풀 생성 성공");
        let guard = lock_conn(&pool, "test-mem-pool").expect("락 획득 성공");
        let settings_id: i64 = guard
            .query_row("SELECT id FROM app_settings WHERE id = 1", [], |row| {
                row.get(0)
            })
            .expect("기본 app_settings 행 조회 실패");
        assert_eq!(settings_id, 1);

        // NULL 입력은 빈 벡터로 복원되어야 합니다.
        let from_null =
            deserialize_string_vec(None, "tech_tags", "trace-null").expect("NULL은 빈 Vec 허용");
        assert!(from_null.is_empty());

        // 손상된 JSON은 DB_ERROR_DESERIALIZE_FAILED를 반환해야 합니다.
        let err = deserialize_string_vec(Some("{bad".to_string()), "tech_tags", "trace-bad-json")
            .expect_err("손상된 JSON은 실패해야 합니다");
        let resp = err.to_response();
        assert_eq!(resp.code, "DB_ERROR_DESERIALIZE_FAILED");
        assert_eq!(resp.trace_id, "trace-bad-json");
    }

    /// 파일 기반 `open_pool`이 `PRAGMA journal_mode == "wal"`을 활성화하고 다중 스레드 동시 읽기/쓰기를 오류 없이 처리하는지 검증합니다.
    ///
    /// - 목적: WAL 저널 모드 적용 및 `Arc<Mutex<Connection>>` 기반 `DbPool`의 스레드 안전 동시성을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 또는 스레드 조인 실패 시 패닉
    #[test]
    fn test_open_pool_enables_wal_and_supports_concurrent_threads() {
        let unique_dir = std::env::temp_dir().join(format!(
            "jobpilot_wal_concurrent_{}",
            trace_util::generate_trace_id()
        ));
        let db_path = unique_dir.join("wal_concurrent.db");

        let pool = open_pool(&db_path, "trace-wal-init").expect("파일 기반 DB 풀 생성 성공");

        // PRAGMA journal_mode가 wal인지 확인합니다.
        {
            let guard = lock_conn(&pool, "trace-wal-check").expect("락 획득 성공");
            let journal_mode: String = guard
                .query_row("PRAGMA journal_mode;", [], |row| row.get(0))
                .expect("journal_mode 조회 실패");
            assert!(
                journal_mode.eq_ignore_ascii_case("wal"),
                "파일 기반 풀은 WAL 모드여야 합니다: {journal_mode}"
            );
        }

        // 여러 스레드가 동일 DbPool을 공유하며 동시에 쓰기 및 읽기를 수행해도 패닉/오류가 발생하지 않아야 합니다.
        let mut handles = Vec::new();
        for idx in 0..4 {
            let shared_pool = Arc::clone(&pool);
            handles.push(std::thread::spawn(move || {
                let trace = format!("trace-worker-{idx}");
                let guard = lock_conn(&shared_pool, &trace).expect("워커 스레드 락 획득 성공");
                guard
                    .execute(
                        "INSERT INTO job_profiles (profile_name, portfolio_url) VALUES (?1, ?2)",
                        rusqlite::params![
                            format!("동시성 프로필 {idx}"),
                            format!("https://example.com/{idx}")
                        ],
                    )
                    .expect("워커 스레드 프로필 삽입 성공");
                let total: i64 = guard
                    .query_row("SELECT COUNT(*) FROM job_profiles", [], |row| row.get(0))
                    .expect("워커 스레드 카운트 조회 성공");
                assert!(total >= 1);
            }));
        }

        for handle in handles {
            handle.join().expect("워커 스레드가 패닉 없이 종료되어야 합니다");
        }

        let final_count: i64 = lock_conn(&pool, "trace-wal-final")
            .expect("최종 락 획득 성공")
            .query_row("SELECT COUNT(*) FROM job_profiles", [], |row| row.get(0))
            .expect("최종 프로필 수 조회 성공");
        assert_eq!(final_count, 4);

        drop(pool);
        let _ = std::fs::remove_dir_all(&unique_dir);
    }

    /// `lock_conn`의 `Mutex` 포이즌 상태와 `open_pool`의 잘못된 경로 입력에서 `DB_ERROR_CONNECTION_FAILED`가 반환되는지 검증합니다.
    ///
    /// - 목적: 연결 풀 잠금 손상 및 파일 시스템/오픈 실패가 패닉 대신 표준 에러 코드 `DB_ERROR_CONNECTION_FAILED`로 매핑됨을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_connection_pool_poison_and_invalid_path_return_connection_failed() {
        // 1. Mutex poison 상황 검증
        let pool = open_in_memory_pool("trace-poison-setup").expect("인메모리 풀 생성 성공");
        let poisoned_pool = Arc::clone(&pool);
        let handle = std::thread::spawn(move || {
            let _guard = poisoned_pool.lock().expect("의도적 포이즈닝용 락 획득");
            panic!("의도적 뮤텍스 포이즈닝 테스트 패닉");
        });
        assert!(handle.join().is_err(), "보조 스레드는 의도적으로 패닉해야 합니다");

        let poison_err = lock_conn(&pool, "trace-poison-check")
            .expect_err("포이즌된 뮤텍스 락 획득은 실패해야 합니다");
        let poison_resp = poison_err.to_response();
        assert_eq!(poison_resp.code, "DB_ERROR_CONNECTION_FAILED");
        assert_eq!(poison_resp.trace_id, "trace-poison-check");

        // 2. 파일을 부모 디렉터리 경로로 지정해 create_dir_all 실패 유도
        let unique_dir = std::env::temp_dir().join(format!(
            "jobpilot_bad_path_{}",
            trace_util::generate_trace_id()
        ));
        std::fs::create_dir_all(&unique_dir).expect("임시 디렉터리 생성 실패");
        let blocker_file = unique_dir.join("not_a_directory");
        std::fs::write(&blocker_file, b"blocker").expect("차단 파일 생성 실패");

        let invalid_nested_db = blocker_file.join("child.db");
        let mkdir_err = open_pool(&invalid_nested_db, "trace-bad-parent")
            .expect_err("파일을 부모 디렉터리로 지정하면 실패해야 합니다");
        let mkdir_resp = mkdir_err.to_response();
        assert_eq!(mkdir_resp.code, "DB_ERROR_CONNECTION_FAILED");
        assert_eq!(mkdir_resp.trace_id, "trace-bad-parent");

        // 3. 기존 디렉터리 자체를 DB 파일 경로로 지정해 Connection::open 실패 유도
        let open_dir_err = open_pool(&unique_dir, "trace-dir-as-db")
            .expect_err("디렉터리 경로를 SQLite 파일로 열면 실패해야 합니다");
        let open_dir_resp = open_dir_err.to_response();
        assert_eq!(open_dir_resp.code, "DB_ERROR_CONNECTION_FAILED");
        assert_eq!(open_dir_resp.trace_id, "trace-dir-as-db");

        let _ = std::fs::remove_dir_all(&unique_dir);
    }
}
