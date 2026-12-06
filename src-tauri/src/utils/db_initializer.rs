//! SQLite 연결 초기화(WAL/외래키 PRAGMA) 및 코어 테이블·인덱스 DDL 마이그레이션 유틸리티 모듈.

use crate::utils::error_util::{AppDomain, AppError, AppErrorResponse, UxTag};
use crate::utils::trace_util;

/// SQLite 초기화 시 적용할 PRAGMA, 3개 코어 테이블 DDL, 기본 전역 설정 시드 및 인덱스 3종 일괄 스크립트.
///
/// - 목적: `job_profiles`, `job_postings`, `app_settings` 스키마와 성능 인덱스를 멱등하게 생성합니다.
const SCHEMA_MIGRATION_SQL: &str = r#"
PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;

-- 1. 지원 직무 프로필 테이블
CREATE TABLE IF NOT EXISTS job_profiles (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    profile_name TEXT NOT NULL,
    portfolio_url TEXT NOT NULL,
    tech_tags TEXT NOT NULL DEFAULT '[]',
    search_keywords TEXT NOT NULL DEFAULT '[]',
    blacklist_keywords TEXT NOT NULL DEFAULT '[]',
    saramin_resume_title TEXT,
    jobkorea_resume_title TEXT,
    incruit_resume_title TEXT,
    career_min INTEGER NOT NULL DEFAULT 0,
    career_max INTEGER,
    include_newbie INTEGER NOT NULL DEFAULT 1,
    include_irrelevant INTEGER NOT NULL DEFAULT 1,
    requires_tech_stack INTEGER NOT NULL DEFAULT 0,
    is_active INTEGER NOT NULL DEFAULT 1,
    created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP
);

-- 2. 수집된 공고 테이블 (RRF 앙상블 점수 및 지원 상태 추적)
CREATE TABLE IF NOT EXISTS job_postings (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    platform TEXT NOT NULL,
    external_id TEXT NOT NULL,
    profile_id INTEGER REFERENCES job_profiles(id) ON DELETE SET NULL,
    company_name TEXT NOT NULL,
    title TEXT NOT NULL,
    detail_url TEXT NOT NULL,
    deadline TEXT,
    applicants_count INTEGER NOT NULL DEFAULT 0,
    is_remote INTEGER NOT NULL DEFAULT 0,
    location TEXT,
    tech_tags TEXT DEFAULT '[]',
    rrf_score REAL NOT NULL DEFAULT 0.0,
    match_score INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'NEW',
    applied_at DATETIME,
    created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    UNIQUE(platform, external_id)
);

-- 3. 앱 전역 설정 테이블 (단일 행 보장)
CREATE TABLE IF NOT EXISTS app_settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    gemini_api_key TEXT,
    blacklist_keywords TEXT NOT NULL DEFAULT '[]',
    global_skills TEXT NOT NULL DEFAULT '[]',
    preferred_locations TEXT NOT NULL DEFAULT '["서울","경기"]',
    linked_social_provider TEXT NOT NULL DEFAULT 'NONE',
    updated_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP
);

-- 초기 전역 설정 행 자동 생성
INSERT OR IGNORE INTO app_settings (id) VALUES (1);

-- 인덱스 생성 (성능 최적화)
CREATE INDEX IF NOT EXISTS idx_postings_status ON job_postings(status);
CREATE INDEX IF NOT EXISTS idx_postings_match_score ON job_postings(match_score DESC);
CREATE INDEX IF NOT EXISTS idx_postings_rrf ON job_postings(rrf_score DESC);
"#;

/// SQLite 데이터베이스 연결에 PRAGMA 설정, 테이블 DDL, 기본 설정 시드 및 인덱스를 초기화합니다.
///
/// - 목적: 애플리케이션 시작 시 또는 테스트용 DB 생성 시 3개 코어 테이블과 3종 인덱스를 멱등하게 구축합니다.
/// - 입력/인자: `conn` - 초기화를 수행할 `rusqlite::Connection` 참조, `trace_id` - 요청/시작 분산 추적 식별자
/// - 반환값: 마이그레이션 성공 시 `Ok(())`
/// - 에러: PRAGMA 적용, DDL 생성 또는 초기 시드 삽입 실패 시 `DB_FATAL_MIGRATION_FAILED` 코드의 `AppError` 반환
#[allow(dead_code)] // Task 02~08 SQLite 초기화 및 단위 테스트에서 사용 예정
#[allow(clippy::result_large_err)] // Task 01 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
#[tracing::instrument(skip(conn, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
pub fn initialize_database(conn: &rusqlite::Connection, trace_id: &str) -> Result<(), AppError> {
    // 빈 문자열이나 공백 trace_id가 전달되더라도 스팬과 후속 로그에 유효한 UUID v4가 남도록 즉시 정규화합니다.
    let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
    tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

    tracing::info!(
        trace_id = %resolved_trace_id,
        "SQLite 데이터베이스 스키마 마이그레이션을 시작합니다."
    );

    // execute_batch를 사용하는 이유:
    // SQLite에서 `PRAGMA journal_mode = WAL;`은 결과 행("wal" 또는 "memory")을 반환하므로
    // 단일 문장용 `execute()`를 호출하면 결과 행 반환 오류(ExecuteReturnedResults)가 발생합니다.
    // `execute_batch()`는 다중 DDL/PRAGMA 문장을 결과 행 오류 없이 순차 일괄 실행합니다.
    let empty_params: [&dyn std::fmt::Debug; 0] = [];
    tracing::debug!(
        target: "db::query",
        trace_id = %resolved_trace_id,
        sql = %SCHEMA_MIGRATION_SQL,
        params = ?empty_params,
        "Executing SQL"
    );

    conn.execute_batch(SCHEMA_MIGRATION_SQL).map_err(|err| {
        tracing::error!(
            trace_id = %resolved_trace_id,
            error = %err,
            "SQLite 스키마 마이그레이션에 실패했습니다."
        );
        AppError::Structured(AppErrorResponse::new(
            AppDomain::Db,
            UxTag::Fatal,
            "MIGRATION_FAILED",
            format!("SQLite 스키마 마이그레이션에 실패했습니다: {err}"),
            resolved_trace_id.as_str(),
        ))
    })?;

    ensure_app_settings_linked_social_column(conn, &resolved_trace_id)?;
    ensure_app_settings_global_skills_column(conn, &resolved_trace_id)?;
    ensure_job_profiles_career_columns(conn, &resolved_trace_id)?;
    ensure_job_profiles_requires_tech_stack_column(conn, &resolved_trace_id)?;
    ensure_job_profiles_blacklist_column(conn, &resolved_trace_id)?;

    let deleted_incruit = conn
        .execute("DELETE FROM job_postings WHERE platform = 'INCRUIT'", [])
        .map_err(|err| {
            AppError::database(
                "MIGRATION_FAILED",
                format!("인크루트(INCRUIT) 기존 공고 정리에 실패했습니다: {err}"),
                &resolved_trace_id,
                err,
            )
        })?;
    if deleted_incruit > 0 {
        tracing::info!(
            trace_id = %resolved_trace_id,
            deleted_incruit,
            "SQLite DB에서 기존 인크루트(INCRUIT) 공고를 일괄 삭제했습니다."
        );
    }

    let today_ymd = chrono::Local::now().format("%Y-%m-%d").to_string();
    crate::repositories::JobRepository::cleanup_expired_job_postings_conn(
        conn,
        &today_ymd,
        &resolved_trace_id,
    )?;

    tracing::info!(
        trace_id = %resolved_trace_id,
        "SQLite 데이터베이스 스키마 마이그레이션을 완료했습니다."
    );
    Ok(())
}

/// 기존 DB에 `app_settings.linked_social_provider` 컬럼이 없을 경우 멱등하게 추가합니다.
#[allow(clippy::result_large_err)]
fn ensure_app_settings_linked_social_column(
    conn: &rusqlite::Connection,
    trace_id: &str,
) -> Result<(), AppError> {
    let mut stmt = conn
        .prepare("PRAGMA table_info(app_settings)")
        .map_err(|err| {
            AppError::database(
                "MIGRATION_FAILED",
                format!("app_settings 스키마 점검에 실패했습니다: {err}"),
                trace_id,
                err,
            )
        })?;
    let columns = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|err| {
            AppError::database(
                "MIGRATION_FAILED",
                format!("app_settings 컬럼 목록 조회에 실패했습니다: {err}"),
                trace_id,
                err,
            )
        })?;

    let mut has_column = false;
    for col in columns {
        if col.map_err(|err| {
            AppError::database(
                "MIGRATION_FAILED",
                format!("app_settings 컬럼명 읽기에 실패했습니다: {err}"),
                trace_id,
                err,
            )
        })? == "linked_social_provider"
        {
            has_column = true;
            break;
        }
    }

    if !has_column {
        conn.execute(
            "ALTER TABLE app_settings ADD COLUMN linked_social_provider TEXT NOT NULL DEFAULT 'NONE'",
            [],
        )
        .map_err(|err| {
            AppError::database(
                "MIGRATION_FAILED",
                format!("linked_social_provider 컬럼 추가에 실패했습니다: {err}"),
                trace_id,
                err,
            )
        })?;
    }

    Ok(())
}

/// 기존 DB에 `app_settings.global_skills` 컬럼이 없을 경우 멱등하게 추가하고, 기존 프로필의 `tech_tags` 합집합을 1회 이관합니다.
#[allow(clippy::result_large_err)]
fn ensure_app_settings_global_skills_column(
    conn: &rusqlite::Connection,
    trace_id: &str,
) -> Result<(), AppError> {
    let mut stmt = conn
        .prepare("PRAGMA table_info(app_settings)")
        .map_err(|err| {
            AppError::database(
                "MIGRATION_FAILED",
                format!("app_settings 스키마 점검에 실패했습니다: {err}"),
                trace_id,
                err,
            )
        })?;
    let columns = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|err| {
            AppError::database(
                "MIGRATION_FAILED",
                format!("app_settings 컬럼 목록 조회에 실패했습니다: {err}"),
                trace_id,
                err,
            )
        })?;

    let mut has_column = false;
    for col in columns {
        if col.map_err(|err| {
            AppError::database(
                "MIGRATION_FAILED",
                format!("app_settings 컬럼명 읽기에 실패했습니다: {err}"),
                trace_id,
                err,
            )
        })? == "global_skills"
        {
            has_column = true;
            break;
        }
    }

    if !has_column {
        conn.execute(
            "ALTER TABLE app_settings ADD COLUMN global_skills TEXT NOT NULL DEFAULT '[]'",
            [],
        )
        .map_err(|err| {
            AppError::database(
                "MIGRATION_FAILED",
                format!("global_skills 컬럼 추가에 실패했습니다: {err}"),
                trace_id,
                err,
            )
        })?;
    }

    // 기존 프로필에 tech_tags가 있고 global_skills가 비어 있으면 1회 이관
    let current_global: Option<String> = conn
        .query_row(
            "SELECT global_skills FROM app_settings WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .ok();
    if current_global.as_deref() == Some("[]") {
        let mut prof_stmt = conn
            .prepare("SELECT tech_tags FROM job_profiles WHERE tech_tags IS NOT NULL AND tech_tags != '[]'")
            .map_err(|err| {
                AppError::database(
                    "MIGRATION_FAILED",
                    format!("기존 tech_tags 이관 조회에 실패했습니다: {err}"),
                    trace_id,
                    err,
                )
            })?;
        let tag_rows = prof_stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|err| {
                AppError::database(
                    "MIGRATION_FAILED",
                    format!("기존 tech_tags 행 읽기에 실패했습니다: {err}"),
                    trace_id,
                    err,
                )
            })?;

        let mut merged: Vec<String> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for raw_json in tag_rows.flatten() {
            if let Ok(parsed) = serde_json::from_str::<Vec<String>>(&raw_json) {
                for tag in parsed {
                    let trimmed = tag.trim().to_string();
                    if !trimmed.is_empty() && seen.insert(trimmed.to_ascii_lowercase()) {
                        merged.push(trimmed);
                    }
                }
            }
        }
        if !merged.is_empty() {
            let migrated_json = serde_json::to_string(&merged).unwrap_or_else(|_| "[]".to_string());
            conn.execute(
                "UPDATE app_settings SET global_skills = ?1 WHERE id = 1",
                rusqlite::params![migrated_json],
            )
            .map_err(|err| {
                AppError::database(
                    "MIGRATION_FAILED",
                    format!("global_skills 1회 이관 저장에 실패했습니다: {err}"),
                    trace_id,
                    err,
                )
            })?;
        }
    }

    Ok(())
}

/// 기존 DB에 `job_profiles.blacklist_keywords` 컬럼이 없을 경우 멱등하게 추가하고,
/// `app_settings.blacklist_keywords`에 값이 있으면 기존 프로필에 1회 복사합니다.
#[allow(clippy::result_large_err)]
fn ensure_job_profiles_blacklist_column(
    conn: &rusqlite::Connection,
    trace_id: &str,
) -> Result<(), AppError> {
    let mut stmt = conn
        .prepare("PRAGMA table_info(job_profiles)")
        .map_err(|err| {
            AppError::database(
                "MIGRATION_FAILED",
                format!("job_profiles 스키마 점검에 실패했습니다: {err}"),
                trace_id,
                err,
            )
        })?;
    let columns = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|err| {
            AppError::database(
                "MIGRATION_FAILED",
                format!("job_profiles 컬럼 목록 조회에 실패했습니다: {err}"),
                trace_id,
                err,
            )
        })?;

    let mut has_column = false;
    for col in columns {
        if col.map_err(|err| {
            AppError::database(
                "MIGRATION_FAILED",
                format!("job_profiles 컬럼명 읽기에 실패했습니다: {err}"),
                trace_id,
                err,
            )
        })? == "blacklist_keywords"
        {
            has_column = true;
            break;
        }
    }

    if !has_column {
        conn.execute(
            "ALTER TABLE job_profiles ADD COLUMN blacklist_keywords TEXT NOT NULL DEFAULT '[]'",
            [],
        )
        .map_err(|err| {
            AppError::database(
                "MIGRATION_FAILED",
                format!("job_profiles.blacklist_keywords 컬럼 추가에 실패했습니다: {err}"),
                trace_id,
                err,
            )
        })?;

        let global_blacklist: Option<String> = conn
            .query_row(
                "SELECT blacklist_keywords FROM app_settings WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .ok();
        if let Some(ref json) = global_blacklist {
            let trimmed = json.trim();
            if !trimmed.is_empty() && trimmed != "[]" {
                conn.execute(
                    "UPDATE job_profiles SET blacklist_keywords = ?1 WHERE blacklist_keywords = '[]'",
                    rusqlite::params![trimmed],
                )
                .map_err(|err| {
                    AppError::database(
                        "MIGRATION_FAILED",
                        format!("기존 전역 기피어 프로필 이관에 실패했습니다: {err}"),
                        trace_id,
                        err,
                    )
                })?;
            }
        }
    }

    Ok(())
}

/// 기존 DB에 `job_profiles.requires_tech_stack` 컬럼이 없을 경우 멱등하게 추가합니다.
#[allow(clippy::result_large_err)]
fn ensure_job_profiles_requires_tech_stack_column(
    conn: &rusqlite::Connection,
    trace_id: &str,
) -> Result<(), AppError> {
    let mut stmt = conn
        .prepare("PRAGMA table_info(job_profiles)")
        .map_err(|err| {
            AppError::database(
                "MIGRATION_FAILED",
                format!("job_profiles 스키마 점검에 실패했습니다: {err}"),
                trace_id,
                err,
            )
        })?;
    let columns = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|err| {
            AppError::database(
                "MIGRATION_FAILED",
                format!("job_profiles 컬럼 목록 조회에 실패했습니다: {err}"),
                trace_id,
                err,
            )
        })?;

    let mut has_column = false;
    for col in columns {
        if col.map_err(|err| {
            AppError::database(
                "MIGRATION_FAILED",
                format!("job_profiles 컬럼명 읽기에 실패했습니다: {err}"),
                trace_id,
                err,
            )
        })? == "requires_tech_stack"
        {
            has_column = true;
            break;
        }
    }

    if !has_column {
        conn.execute(
            "ALTER TABLE job_profiles ADD COLUMN requires_tech_stack INTEGER NOT NULL DEFAULT 0",
            [],
        )
        .map_err(|err| {
            AppError::database(
                "MIGRATION_FAILED",
                format!("requires_tech_stack 컬럼 추가에 실패했습니다: {err}"),
                trace_id,
                err,
            )
        })?;
        // 기존 프로필 중 tech_tags가 이미 입력된 프로필은 기술스택 필요(1)로 보존
        conn.execute(
            "UPDATE job_profiles SET requires_tech_stack = 1 WHERE tech_tags IS NOT NULL AND tech_tags != '[]' AND trim(tech_tags) != ''",
            [],
        )
        .map_err(|err| {
            AppError::database(
                "MIGRATION_FAILED",
                format!("기존 프로필 requires_tech_stack 보정에 실패했습니다: {err}"),
                trace_id,
                err,
            )
        })?;
    }

    Ok(())
}

/// 기존 DB에 `job_profiles`의 경력 조건 컬럼(`career_min`, `career_max`, `include_newbie`, `include_irrelevant`)이 없을 경우 멱등하게 추가합니다.
#[allow(clippy::result_large_err)]
fn ensure_job_profiles_career_columns(
    conn: &rusqlite::Connection,
    trace_id: &str,
) -> Result<(), AppError> {
    let mut stmt = conn
        .prepare("PRAGMA table_info(job_profiles)")
        .map_err(|err| {
            AppError::database(
                "MIGRATION_FAILED",
                format!("job_profiles 스키마 점검에 실패했습니다: {err}"),
                trace_id,
                err,
            )
        })?;
    let columns = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|err| {
            AppError::database(
                "MIGRATION_FAILED",
                format!("job_profiles 컬럼 목록 조회에 실패했습니다: {err}"),
                trace_id,
                err,
            )
        })?;

    let mut existing = std::collections::HashSet::new();
    for col in columns {
        let name = col.map_err(|err| {
            AppError::database(
                "MIGRATION_FAILED",
                format!("job_profiles 컬럼명 읽기에 실패했습니다: {err}"),
                trace_id,
                err,
            )
        })?;
        existing.insert(name);
    }

    let migrations = [
        (
            "career_min",
            "ALTER TABLE job_profiles ADD COLUMN career_min INTEGER NOT NULL DEFAULT 0",
        ),
        (
            "career_max",
            "ALTER TABLE job_profiles ADD COLUMN career_max INTEGER",
        ),
        (
            "include_newbie",
            "ALTER TABLE job_profiles ADD COLUMN include_newbie INTEGER NOT NULL DEFAULT 1",
        ),
        (
            "include_irrelevant",
            "ALTER TABLE job_profiles ADD COLUMN include_irrelevant INTEGER NOT NULL DEFAULT 1",
        ),
    ];

    for (col_name, alter_sql) in migrations {
        if !existing.contains(col_name) {
            conn.execute(alter_sql, []).map_err(|err| {
                AppError::database(
                    "MIGRATION_FAILED",
                    format!("{col_name} 컬럼 추가에 실패했습니다: {err}"),
                    trace_id,
                    err,
                )
            })?;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    /// 시나리오 1: 인메모리 DB 초기화 시 3개 테이블, 3개 인덱스, `app_settings` 기본 행(`id = 1`)이 생성되고 재실행 시 멱등성이 유지되는지 검증합니다.
    ///
    /// - 목적: `initialize_database`가 DDL 스펙과 정확히 일치하는 스키마를 생성하고 반복 호출에서도 기존 데이터를 보존함을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_initialize_database_creates_tables_indexes_default_settings_and_is_idempotent() {
        let conn = Connection::open_in_memory().expect("인메모리 SQLite 연결 열기 실패");

        // 최초 초기화(빈 trace_id 전달 시에도 정상 동작해야 함)
        initialize_database(&conn, "").expect("최초 DB 마이그레이션은 성공해야 합니다");

        // 최초 초기화 직후 app_settings 기본 행(id = 1) 및 기본값 확인
        let (init_id, init_api_key, init_blacklist, init_preferred, init_updated_at): (
            i64,
            Option<String>,
            String,
            String,
            Option<String>,
        ) = conn
            .query_row(
                "SELECT id, gemini_api_key, blacklist_keywords, preferred_locations, updated_at FROM app_settings WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
            )
            .expect("초기 app_settings 기본 행 조회 실패");
        assert_eq!(init_id, 1);
        assert!(init_api_key.is_none(), "초기 gemini_api_key는 NULL이어야 합니다");
        assert_eq!(
            init_blacklist,
            r#"[]"#
        );
        assert_eq!(init_preferred, r#"["서울","경기"]"#);
        assert!(init_updated_at.is_some(), "초기 updated_at 타임스탬프가 설정되어야 합니다");

        // 기존 데이터 보존 여부 확인을 위해 사용자 설정 값을 일부 수정해 둡니다.
        conn.execute(
            "UPDATE app_settings SET gemini_api_key = ?1 WHERE id = 1",
            ["test-gemini-key-keep"],
        )
        .expect("테스트용 설정 갱신 실패");

        // 반복 호출(멱등성 검증)
        initialize_database(&conn, "migration-idempotent-01")
            .expect("반복 DB 마이그레이션은 오류 없이 멱등하게 성공해야 합니다");

        // 1. 3개 코어 테이블 존재 확인
        let mut table_stmt = conn
            .prepare(
                "SELECT name FROM sqlite_master WHERE type = 'table' AND name IN ('job_profiles', 'job_postings', 'app_settings') ORDER BY name ASC",
            )
            .expect("테이블 조회 SQL 준비 실패");
        let tables: Vec<String> = table_stmt
            .query_map([], |row| row.get(0))
            .expect("테이블 목록 조회 실패")
            .collect::<Result<Vec<_>, _>>()
            .expect("테이블 이름 수집 실패");
        assert_eq!(
            tables,
            vec!["app_settings", "job_postings", "job_profiles"]
        );

        // 2. 3개 인덱스 존재 확인
        let mut idx_stmt = conn
            .prepare(
                "SELECT name FROM sqlite_master WHERE type = 'index' AND name IN ('idx_postings_status', 'idx_postings_match_score', 'idx_postings_rrf') ORDER BY name ASC",
            )
            .expect("인덱스 조회 SQL 준비 실패");
        let indexes: Vec<String> = idx_stmt
            .query_map([], |row| row.get(0))
            .expect("인덱스 목록 조회 실패")
            .collect::<Result<Vec<_>, _>>()
            .expect("인덱스 이름 수집 실패");
        assert_eq!(
            indexes,
            vec![
                "idx_postings_match_score",
                "idx_postings_rrf",
                "idx_postings_status"
            ]
        );

        // 3. app_settings 기본 행(id = 1) 및 기본값·멱등 보존 확인
        let (id, api_key, blacklist_json, preferred_json): (i64, Option<String>, String, String) =
            conn.query_row(
                "SELECT id, gemini_api_key, blacklist_keywords, preferred_locations FROM app_settings WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .expect("app_settings 기본 행 조회 실패");

        assert_eq!(id, 1);
        assert_eq!(api_key.as_deref(), Some("test-gemini-key-keep"));
        assert_eq!(
            blacklist_json,
            r#"[]"#
        );
        assert_eq!(preferred_json, r#"["서울","경기"]"#);

        // 4. 외래키 활성화(PRAGMA foreign_keys = ON) 확인
        let fk_enabled: i64 = conn
            .query_row("PRAGMA foreign_keys;", [], |row| row.get(0))
            .expect("foreign_keys PRAGMA 조회 실패");
        assert_eq!(fk_enabled, 1, "외래키 제약조건이 활성화되어 있어야 합니다");
    }

    /// 시나리오 4: `app_settings`에 `id = 2`인 행을 삽입하려 할 때 `CHECK (id = 1)` 제약조건으로 실패하는지 검증합니다.
    ///
    /// - 목적: 전역 설정 테이블의 단일 행 보장 제약이 SQLite 스키마 수준에서 강제됨을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_app_settings_rejects_id_other_than_one_via_check_constraint() {
        let conn = Connection::open_in_memory().expect("인메모리 SQLite 연결 열기 실패");
        initialize_database(&conn, "test-check-constraint")
            .expect("DB 마이그레이션은 성공해야 합니다");

        let err = conn
            .execute("INSERT INTO app_settings (id) VALUES (2)", [])
            .expect_err("id = 2 삽입은 CHECK (id = 1) 제약조건에 의해 실패해야 합니다");

        let err_msg = err.to_string();
        assert!(
            err_msg.contains("CHECK constraint failed"),
            "CHECK 제약조건 실패 오류여야 합니다: {err_msg}"
        );

        let update_err = conn
            .execute("UPDATE app_settings SET id = 2 WHERE id = 1", [])
            .expect_err("id = 2로 갱신 시도 역시 CHECK (id = 1) 제약조건에 의해 실패해야 합니다");
        let update_err_msg = update_err.to_string();
        assert!(
            update_err_msg.contains("CHECK constraint failed"),
            "UPDATE 시에도 CHECK 제약조건 실패 오류여야 합니다: {update_err_msg}"
        );
    }
}
