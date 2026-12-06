//! 앱 전역 설정(`app_settings`) 단일 행 조회 및 갱신을 담당하는 리포지토리 모듈.

use rusqlite::OptionalExtension;

use crate::models::{normalize_linked_social_provider, AppSettings};
use crate::repositories::{
    db_not_found, db_query_error, deserialize_string_vec, lock_conn, log_sql,
    serialize_string_vec, DbPool,
};
use crate::utils::error_util::AppError;
use crate::utils::trace_util;

/// SQLite `app_settings` 테이블 행을 JSON 역직렬화 전 원시 튜플로 표현하기 위한 내부 타입 별칭.
#[allow(clippy::type_complexity)] // models/ 외부에 SQLite 행 구조체 선언을 피하기 위해 튜플 별칭 사용
type RawSettingsTuple = (
    i64,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// SQLite 결과 행(`rusqlite::Row`)에서 원시 설정 컬럼 튜플을 추출합니다.
///
/// - 목적: SQL 조회 실패와 JSON 역직렬화 실패를 분리해 정확한 에러 코드를 반환할 수 있도록 합니다.
/// - 입력/인자: `row` - SQLite 쿼리 결과 행 참조
/// - 반환값: 원시 컬럼 값이 담긴 `RawSettingsTuple`
/// - 에러: 컬럼 타입 불일치 또는 인덱스 오류 시 `rusqlite::Error`
fn extract_raw_settings(row: &rusqlite::Row<'_>) -> Result<RawSettingsTuple, rusqlite::Error> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
    ))
}

/// 원시 행 튜플을 JSON 역직렬화를 거쳐 `AppSettings` 엔티티로 변환합니다.
///
/// - 목적: `blacklist_keywords`와 `preferred_locations` JSON 배열 문자열을 `Vec<String>`으로 복원합니다.
/// - 입력/인자: `raw` - 원시 설정 컬럼 튜플, `trace_id` - 정규화된 추적 식별자
/// - 반환값: 복원된 `AppSettings`
/// - 에러: JSON 컬럼 파싱 실패 시 `DB_ERROR_DESERIALIZE_FAILED`
#[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
fn map_raw_settings(raw: RawSettingsTuple, trace_id: &str) -> Result<AppSettings, AppError> {
    let (
        id,
        gemini_api_key,
        blacklist_keywords_json,
        global_skills_json,
        preferred_locations_json,
        linked_social_provider_raw,
        updated_at,
    ) = raw;

    let blacklist_keywords =
        deserialize_string_vec(blacklist_keywords_json, "blacklist_keywords", trace_id)?;
    let global_skills =
        deserialize_string_vec(global_skills_json, "global_skills", trace_id)?;
    let preferred_locations =
        deserialize_string_vec(preferred_locations_json, "preferred_locations", trace_id)?;
    let linked_social_provider = linked_social_provider_raw
        .as_deref()
        .map(normalize_linked_social_provider)
        .unwrap_or_else(|| "NONE".to_string());

    Ok(AppSettings {
        id,
        gemini_api_key,
        blacklist_keywords,
        global_skills,
        preferred_locations,
        linked_social_provider,
        updated_at,
    })
}

/// 앱 전역 설정(`app_settings`) 단일 행 영속화 전담 리포지토리.
#[allow(dead_code)] // Task 05~08 필터링·LLM·전역 설정 서비스 및 IPC 계층에서 사용 예정
pub struct SettingsRepository;

#[allow(dead_code)] // Task 05~08 필터링·LLM·전역 설정 서비스 및 IPC 계층에서 사용 예정
impl SettingsRepository {
    /// `app_settings` 테이블의 단일 전역 설정 행(`id = 1`)을 조회합니다.
    ///
    /// - 목적: DB 초기화 시 시드된 기본 설정 또는 사용자가 저장한 최신 설정을 도메인 객체로 반환합니다.
    /// - 입력/인자: `conn` - 공유 DB 연결 풀, `trace_id` - 분산 추적 식별자
    /// - 반환값: 조회된 `AppSettings`
    /// - 에러: 설정 행 부재 시 `DB_WARN_NOT_FOUND`, JSON 파싱 실패 시 `DB_ERROR_DESERIALIZE_FAILED`, SQL/락 오류 시 해당 `AppError`
    #[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
    #[tracing::instrument(skip(conn, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
    pub fn get_settings(conn: &DbPool, trace_id: &str) -> Result<AppSettings, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        let sql = "SELECT id, gemini_api_key, blacklist_keywords, global_skills, preferred_locations, linked_social_provider, updated_at FROM app_settings WHERE id = 1";
        let empty_params: [&dyn std::fmt::Debug; 0] = [];
        log_sql(&resolved_trace_id, sql, &empty_params);

        let guard = lock_conn(conn, &resolved_trace_id)?;
        let raw_row = guard
            .query_row(sql, [], extract_raw_settings)
            .optional()
            .map_err(|err| {
                db_query_error(
                    format!("전역 설정 조회에 실패했습니다: {err}"),
                    &resolved_trace_id,
                    err,
                )
            })?
            .ok_or_else(|| {
                db_not_found(
                    "전역 설정 행(id=1)을 찾을 수 없습니다.",
                    &resolved_trace_id,
                )
            })?;

        map_raw_settings(raw_row, &resolved_trace_id)
    }

    /// `app_settings` 테이블의 전역 설정 값을 갱신합니다.
    ///
    /// - 목적: `gemini_api_key`, `blacklist_keywords`, `preferred_locations` 및 `updated_at`을 수정합니다.
    /// - 입력/인자: `conn` - 공유 DB 연결 풀, `settings` - 저장할 전역 설정 참조(`settings.id` 기준 `WHERE id = ?4`), `trace_id` - 분산 추적 식별자
    /// - 반환값: 갱신 성공 시 `Ok(())`
    /// - 에러: `settings.id != 1` 등으로 수정된 행이 0건이면 `DB_WARN_NOT_FOUND`, JSON 직렬화 실패 시 `DB_ERROR_DESERIALIZE_FAILED`, SQL/락 오류 시 해당 `AppError`
    #[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
    #[tracing::instrument(skip(conn, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
    pub fn update_settings(
        conn: &DbPool,
        settings: &AppSettings,
        trace_id: &str,
    ) -> Result<(), AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        let blacklist_json = serialize_string_vec(
            &settings.blacklist_keywords,
            "blacklist_keywords",
            &resolved_trace_id,
        )?;
        let global_skills_json = serialize_string_vec(
            &settings.global_skills,
            "global_skills",
            &resolved_trace_id,
        )?;
        let preferred_json = serialize_string_vec(
            &settings.preferred_locations,
            "preferred_locations",
            &resolved_trace_id,
        )?;

        let normalized_social = normalize_linked_social_provider(&settings.linked_social_provider);
        let sql = "UPDATE app_settings SET gemini_api_key = ?1, blacklist_keywords = ?2, global_skills = ?3, preferred_locations = ?4, linked_social_provider = ?5, updated_at = CURRENT_TIMESTAMP WHERE id = ?6";
        log_sql(
            &resolved_trace_id,
            sql,
            &[
                &settings.gemini_api_key,
                &blacklist_json,
                &global_skills_json,
                &preferred_json,
                &normalized_social,
                &settings.id,
            ],
        );

        let guard = lock_conn(conn, &resolved_trace_id)?;
        let rows_affected = guard
            .execute(
                sql,
                rusqlite::params![
                    &settings.gemini_api_key,
                    &blacklist_json,
                    &global_skills_json,
                    &preferred_json,
                    &normalized_social,
                    settings.id,
                ],
            )
            .map_err(|err| {
                db_query_error(
                    format!("전역 설정(id={}) 갱신에 실패했습니다: {err}", settings.id),
                    &resolved_trace_id,
                    err,
                )
            })?;

        if rows_affected == 0 {
            return Err(db_not_found(
                format!("전역 설정 행(id={})을 찾을 수 없습니다.", settings.id),
                &resolved_trace_id,
            ));
        }

        Ok(())
    }

    /// `app_settings.linked_social_provider` 값만 단독 갱신하고 정규화된 제공자 문자열을 반환합니다.
    #[allow(clippy::result_large_err)]
    #[tracing::instrument(skip(conn, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
    pub fn update_linked_social_provider(
        conn: &DbPool,
        provider: &str,
        trace_id: &str,
    ) -> Result<String, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        let normalized = normalize_linked_social_provider(provider);
        let sql = "UPDATE app_settings SET linked_social_provider = ?1, updated_at = CURRENT_TIMESTAMP WHERE id = 1";
        log_sql(&resolved_trace_id, sql, &[&normalized]);

        let guard = lock_conn(conn, &resolved_trace_id)?;
        let rows_affected = guard
            .execute(sql, rusqlite::params![&normalized])
            .map_err(|err| {
                db_query_error(
                    format!("연동 소셜 계정 갱신에 실패했습니다: {err}"),
                    &resolved_trace_id,
                    err,
                )
            })?;

        if rows_affected == 0 {
            return Err(db_not_found(
                "전역 설정 행(id=1)을 찾을 수 없습니다.",
                &resolved_trace_id,
            ));
        }

        Ok(normalized)
    }

    /// `app_settings.global_skills` 값만 단독 갱신하고 정제된 목록을 반환합니다.
    #[allow(clippy::result_large_err)]
    #[tracing::instrument(skip(conn, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
    pub fn update_global_skills(
        conn: &DbPool,
        skills: &[String],
        trace_id: &str,
    ) -> Result<Vec<String>, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        let mut seen = std::collections::HashSet::new();
        let mut normalized = Vec::new();
        for skill in skills {
            let trimmed = skill.trim();
            if !trimmed.is_empty() && seen.insert(trimmed.to_ascii_lowercase()) {
                normalized.push(trimmed.to_string());
            }
        }

        let skills_json = serialize_string_vec(&normalized, "global_skills", &resolved_trace_id)?;
        let sql = "UPDATE app_settings SET global_skills = ?1, updated_at = CURRENT_TIMESTAMP WHERE id = 1";
        log_sql(&resolved_trace_id, sql, &[&skills_json]);

        let guard = lock_conn(conn, &resolved_trace_id)?;
        let rows_affected = guard
            .execute(sql, rusqlite::params![&skills_json])
            .map_err(|err| {
                db_query_error(
                    format!("전역 기술스택(global_skills) 갱신에 실패했습니다: {err}"),
                    &resolved_trace_id,
                    err,
                )
            })?;

        if rows_affected == 0 {
            return Err(db_not_found(
                "전역 설정 행(id=1)을 찾을 수 없습니다.",
                &resolved_trace_id,
            ));
        }

        Ok(normalized)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repositories::open_in_memory_pool;
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::EnvFilter;

    /// `tracing` 로그 출력을 메모리에 캡처하기 위한 테스트용 공유 버퍼 라이터.
    #[derive(Clone)]
    struct TestLogBuffer(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for TestLogBuffer {
        /// 바이트 슬라이스를 공유 테스트 로그 버퍼에 기록합니다.
        ///
        /// - 목적: `db::query` 타겟 `DEBUG` 로그 출력을 메모리에서 검증합니다.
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
        /// - 목적: `std::io::Write` 계약을 충족합니다.
        /// - 입력/인자: 없음
        /// - 반환값: `Ok(())`
        /// - 에러: 없음
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// `get_settings`가 시드된 기본 행(`id = 1`, 한국어 블랙리스트 및 `["서울", "경기"]`)을 정확히 로드하고, `update_settings`로 수정 후 무결하게 복원되는지 검증합니다.
    ///
    /// - 목적: 전역 설정 시드 조회 및 JSON 컬럼·API 키 왕복 갱신을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_settings_get_seed_and_update_roundtrip() {
        let pool = open_in_memory_pool("settings-seed-init").expect("인메모리 풀 생성 실패");

        let seeded =
            SettingsRepository::get_settings(&pool, "trace-seed-get").expect("기본 설정 조회 실패");
        assert_eq!(seeded.id, 1);
        assert!(seeded.gemini_api_key.is_none());
        assert!(seeded.blacklist_keywords.is_empty());
        assert!(seeded.global_skills.is_empty());
        assert_eq!(seeded.preferred_locations, vec!["서울", "경기"]);
        assert!(seeded.updated_at.is_some());

        let updated_payload = AppSettings {
            id: 1,
            gemini_api_key: Some("AIza-test-key-12345".to_string()),
            blacklist_keywords: vec!["국비".to_string(), "SI파견".to_string()],
            global_skills: vec!["Rust".to_string(), "TypeScript".to_string()],
            preferred_locations: vec!["서울".to_string(), "판교".to_string(), "재택".to_string()],
            linked_social_provider: "KAKAO".to_string(),
            updated_at: None,
        };

        SettingsRepository::update_settings(&pool, &updated_payload, "trace-settings-upd")
            .expect("전역 설정 수정은 성공해야 합니다");

        let reloaded = SettingsRepository::get_settings(&pool, "trace-settings-after")
            .expect("수정된 전역 설정 조회 실패");
        assert_eq!(reloaded.id, 1);
        assert_eq!(
            reloaded.gemini_api_key.as_deref(),
            Some("AIza-test-key-12345")
        );
        assert_eq!(reloaded.blacklist_keywords, vec!["국비", "SI파견"]);
        assert_eq!(reloaded.preferred_locations, vec!["서울", "판교", "재택"]);
        assert!(reloaded.updated_at.is_some());
    }

    /// `update_settings`에 `id != 1`을 전달하거나 `app_settings` 행이 없을 때 `DB_WARN_NOT_FOUND`가 반환되는지 검증합니다.
    ///
    /// - 목적: 단일 행(`id = 1`) 이외의 대상 수정 및 미존재 조회가 표준 경고 에러로 처리됨을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_settings_not_found_on_invalid_id_or_missing_row() {
        let pool = open_in_memory_pool("settings-not-found-init").expect("인메모리 풀 생성 실패");

        let invalid_id_settings = AppSettings {
            id: 2,
            gemini_api_key: None,
            blacklist_keywords: vec!["국비".to_string()],
            global_skills: Vec::new(),
            preferred_locations: vec!["서울".to_string()],
            linked_social_provider: "NONE".to_string(),
            updated_at: None,
        };

        let upd_err =
            SettingsRepository::update_settings(&pool, &invalid_id_settings, "trace-id-2")
                .expect_err("id = 2 설정 수정은 DB_WARN_NOT_FOUND를 반환해야 합니다");
        let upd_resp = upd_err.to_response();
        assert_eq!(upd_resp.code, "DB_WARN_NOT_FOUND");
        assert_eq!(upd_resp.trace_id, "trace-id-2");

        // 테스트를 위해 시드 행을 삭제한 뒤 get_settings 호출 시 DB_WARN_NOT_FOUND 반환 확인
        {
            let guard = lock_conn(&pool, "delete-seed").expect("락 획득 실패");
            guard
                .execute("DELETE FROM app_settings WHERE id = 1", [])
                .expect("시드 행 삭제 실패");
        }

        let get_err = SettingsRepository::get_settings(&pool, "")
            .expect_err("시드 행이 없으면 DB_WARN_NOT_FOUND를 반환해야 합니다");
        let get_resp = get_err.to_response();
        assert_eq!(get_resp.code, "DB_WARN_NOT_FOUND");
        assert_eq!(get_resp.trace_id.len(), 36);
    }

    /// `app_settings` 테이블의 JSON 컬럼이 손상된 경우 `DB_ERROR_DESERIALIZE_FAILED`가 반환되는지 검증합니다.
    ///
    /// - 목적: `blacklist_keywords` 또는 `preferred_locations` 손상 시 역직렬화 에러 코드 반환을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_settings_corrupted_json_returns_deserialize_failed() {
        let pool = open_in_memory_pool("settings-bad-json").expect("인메모리 풀 생성 실패");
        {
            let guard = lock_conn(&pool, "corrupt-settings").expect("락 획득 실패");
            guard
                .execute(
                    "UPDATE app_settings SET preferred_locations = '{corrupt-json' WHERE id = 1",
                    [],
                )
                .expect("손상 JSON 업데이트 실패");
        }

        let err = SettingsRepository::get_settings(&pool, "trace-settings-bad-json")
            .expect_err("손상 JSON 조회는 DB_ERROR_DESERIALIZE_FAILED를 반환해야 합니다");
        let resp = err.to_response();
        assert_eq!(resp.code, "DB_ERROR_DESERIALIZE_FAILED");
        assert_eq!(resp.trace_id, "trace-settings-bad-json");
    }

    /// `SettingsRepository` 쿼리 실행 직전 `target: "db::query"` `DEBUG` 로그에 `trace_id`, SQL 전문, 비마스킹 파라미터가 기록되는지 검증합니다.
    ///
    /// - 목적: `gemini_api_key` 등 바인딩 인자가 마스킹 없이 출력되고 빈/명시적 `trace_id` 모두에서 스팬 기록이 안전하게 동작함을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 로그 캡처 또는 포맷 단언 실패 시 패닉
    #[test]
    fn test_settings_repository_emits_unmasked_db_query_debug_logs() {
        let _tracing_guard = trace_util::lock_tracing_for_test();
        let buffer = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let writer = TestLogBuffer(std::sync::Arc::clone(&buffer));

        let subscriber = tracing_subscriber::registry()
            .with(EnvFilter::new("debug"))
            .with(trace_util::TraceIdLayer)
            .with(
                tracing_subscriber::fmt::layer()
                    .with_ansi(false)
                    .with_writer(move || writer.clone())
                    .event_format(trace_util::JobPilotLogFormatter),
            );

        let pool = open_in_memory_pool("settings-log-init").expect("인메모리 풀 생성 실패");

        tracing::subscriber::with_default(subscriber, || {
            tracing::callsite::rebuild_interest_cache();
            let payload = AppSettings {
                id: 1,
                gemini_api_key: Some("unmasked-secret-key-999".to_string()),
                blacklist_keywords: vec!["국비".to_string()],
                global_skills: Vec::new(),
                preferred_locations: vec!["서울".to_string()],
                linked_social_provider: "NONE".to_string(),
                updated_at: None,
            };

            SettingsRepository::update_settings(&pool, &payload, "trace-settings-sql-01")
                .expect("설정 수정 성공");
            let loaded = SettingsRepository::get_settings(&pool, "").expect("빈 trace_id 조회 성공");
            assert_eq!(
                loaded.gemini_api_key.as_deref(),
                Some("unmasked-secret-key-999")
            );
        });

        let output = String::from_utf8(
            buffer
                .lock()
                .expect("테스트 로그 버퍼 잠금 실패")
                .clone(),
        )
        .expect("로그 출력은 유효한 UTF-8이어야 합니다");

        assert!(
            output.contains("[DEBUG] [db::query] [trace-settings-sql-01] Executing SQL"),
            "명시적 trace_id의 db::query DEBUG 로그가 누락되었습니다:\n{output}"
        );
        assert!(
            output.contains("UPDATE app_settings SET gemini_api_key = ?1"),
            "UPDATE SQL 전문이 로그에 포함되어야 합니다:\n{output}"
        );
        assert!(
            output.contains("unmasked-secret-key-999"),
            "마스킹 없는 바인딩 파라미터가 로그에 포함되어야 합니다:\n{output}"
        );
        assert!(
            output.contains("SELECT id, gemini_api_key, blacklist_keywords, global_skills, preferred_locations, linked_social_provider, updated_at FROM app_settings WHERE id = 1"),
            "SELECT SQL 전문이 로그에 포함되어야 합니다:\n{output}"
        );
        // 두 번째 호출(빈 trace_id)에서도 유효한 UUID v4가 db::query DEBUG 로그에 기록되었는지 확인합니다.
        let select_log_line = output
            .lines()
            .find(|line| {
                line.contains("[DEBUG] [db::query]")
                    && line.contains("FROM app_settings WHERE id = 1")
            })
            .expect("SELECT db::query DEBUG 로그 라인을 찾을 수 없습니다");
        assert!(
            !select_log_line.contains("[-]")
                && !select_log_line.contains("[None]")
                && !select_log_line.contains("[Empty]"),
            "빈 trace_id 호출에서도 유효한 UUID v4가 기록되어야 합니다: {select_log_line}"
        );

        // #[tracing::instrument(..., ret, err)]가 남기는 [INFO]/return= 종료 로그에도 정규화된 trace_id가 출력되는지 확인합니다.
        let return_regex = regex::Regex::new(
            r"^\[\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}\.\d{3}\] \[INFO\] \[job_pilot::repositories::settings_repository\] \[([^\]]+)\] return=.+$",
        )
        .expect("종료 로그 정규식 컴파일 실패");
        let return_lines: Vec<(&str, &str)> = output
            .lines()
            .filter_map(|line| {
                return_regex.captures(line).map(|caps| {
                    (
                        line,
                        caps.get(1)
                            .expect("trace_id 캡처 그룹")
                            .as_str(),
                    )
                })
            })
            .collect();
        assert_eq!(
            return_lines.len(),
            2,
            "update_settings 및 get_settings의 return= 종료 로그 2건이 기록되어야 합니다:\n{output}"
        );
        assert_eq!(return_lines[0].1, "trace-settings-sql-01");
        assert!(return_lines[0].0.contains("return=()"));

        let generated_ret_trace_id = return_lines[1].1;
        assert_ne!(generated_ret_trace_id, "-");
        assert_ne!(generated_ret_trace_id, "None");
        assert_ne!(generated_ret_trace_id, "Empty");
        let parsed_uuid = uuid::Uuid::parse_str(generated_ret_trace_id)
            .expect("빈 trace_id 호출의 return= 종료 로그 trace_id는 유효한 UUID여야 합니다");
        assert_eq!(parsed_uuid.get_version(), Some(uuid::Version::Random));
        assert!(
            select_log_line.contains(&format!("[{generated_ret_trace_id}]")),
            "db::query DEBUG 로그와 return= 종료 로그가 동일한 발급 trace_id를 공유해야 합니다"
        );
    }
}
