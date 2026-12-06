//! 지원 직무 프로필(`job_profiles`) 테이블의 CRUD 쿼리 실행 및 엔티티 매핑을 담당하는 리포지토리 모듈.

use rusqlite::OptionalExtension;

use crate::models::{CareerFilter, JobProfile};
use crate::repositories::{
    db_not_found, db_query_error, deserialize_string_vec, lock_conn, log_sql,
    serialize_string_vec, DbPool,
};
use crate::utils::error_util::AppError;
use crate::utils::trace_util;

/// SQLite `job_profiles` 테이블 행을 JSON 역직렬화 전 원시 튜플로 표현하기 위한 내부 타입 별칭.
#[allow(clippy::type_complexity)] // models/ 외부에 SQLite 행 구조체 선언을 피하기 위해 튜플 별칭 사용
type RawProfileTuple = (
    i64,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    i64,
    Option<i64>,
    i64,
    i64,
    i64,
    i64,
    Option<String>,
    Option<String>,
);

/// SQLite 결과 행(`rusqlite::Row`)에서 원시 프로필 컬럼 튜플을 추출합니다.
///
/// - 목적: 행 매핑 단계와 JSON 역직렬화 단계를 분리하여 손상된 JSON이 `DB_ERROR_DESERIALIZE_FAILED`로 정확히 매핑되도록 합니다.
/// - 입력/인자: `row` - SQLite 쿼리 결과 행 참조
/// - 반환값: 원시 컬럼 값이 담긴 `RawProfileTuple`
/// - 에러: 컬럼 타입 불일치 또는 인덱스 오류 시 `rusqlite::Error`
fn extract_raw_profile(row: &rusqlite::Row<'_>) -> Result<RawProfileTuple, rusqlite::Error> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
        row.get(7)?,
        row.get(8)?,
        row.get(9)?,
        row.get(10)?,
        row.get(11)?,
        row.get(12)?,
        row.get(13)?,
        row.get(14)?,
        row.get(15)?,
        row.get(16)?,
    ))
}

/// 원시 행 튜플을 JSON 역직렬화 및 불리언 변환을 거쳐 `JobProfile` 엔티티로 변환합니다.
///
/// - 목적: SQLite `TEXT`(JSON) 및 `INTEGER`(`0`/`1`) 표현을 도메인 타입으로 복원합니다.
/// - 입력/인자: `raw` - 원시 프로필 컬럼 튜플, `trace_id` - 정규화된 추적 식별자
/// - 반환값: 복원된 `JobProfile`
/// - 에러: JSON 컬럼 파싱 실패 시 `DB_ERROR_DESERIALIZE_FAILED`
#[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
fn map_raw_profile(raw: RawProfileTuple, trace_id: &str) -> Result<JobProfile, AppError> {
    let (
        id,
        profile_name,
        portfolio_url,
        tech_tags_json,
        search_keywords_json,
        blacklist_keywords_json,
        saramin_resume_title,
        jobkorea_resume_title,
        incruit_resume_title,
        career_min_int,
        career_max_int,
        include_newbie_int,
        include_irrelevant_int,
        requires_tech_stack_int,
        is_active_int,
        created_at,
        updated_at,
    ) = raw;

    let tech_tags = deserialize_string_vec(tech_tags_json, "tech_tags", trace_id)?;
    let search_keywords =
        deserialize_string_vec(search_keywords_json, "search_keywords", trace_id)?;
    let blacklist_keywords =
        deserialize_string_vec(blacklist_keywords_json, "blacklist_keywords", trace_id)?;
    let career_filter = CareerFilter {
        career_min: u8::try_from(career_min_int.clamp(0, 20)).unwrap_or(0),
        career_max: career_max_int.map(|v| u8::try_from(v.clamp(1, 20)).unwrap_or(20)),
        include_newbie: include_newbie_int != 0,
        include_irrelevant: include_irrelevant_int != 0,
    };

    Ok(JobProfile {
        id: Some(id),
        profile_name,
        portfolio_url,
        tech_tags,
        search_keywords,
        blacklist_keywords,
        saramin_resume_title,
        jobkorea_resume_title,
        incruit_resume_title,
        career_filter,
        requires_tech_stack: requires_tech_stack_int != 0,
        is_active: is_active_int != 0,
        created_at,
        updated_at,
    })
}

/// 지원 직무 프로필(`job_profiles`) 영속화 전담 리포지토리.
#[allow(dead_code)] // Task 05~08 프로필 서비스 및 IPC 계층에서 사용 예정
pub struct ProfileRepository;

#[allow(dead_code)] // Task 05~08 프로필 서비스 및 IPC 계층에서 사용 예정
impl ProfileRepository {
    /// 신규 지원 직무 프로필을 `job_profiles` 테이블에 삽입하고 생성된 기본 키(`id`)를 반환합니다.
    ///
    /// - 목적: `tech_tags`와 `search_keywords`를 JSON 문자열로 직렬화하고 `is_active`를 정수(`0`/`1`)로 변환해 저장합니다.
    /// - 입력/인자: `conn` - 공유 DB 연결 풀, `profile` - 저장할 직무 프로필 참조, `trace_id` - 분산 추적 식별자
    /// - 반환값: 삽입된 행의 `id` (`i64`)
    /// - 에러: 락 획득 실패(`DB_ERROR_CONNECTION_FAILED`), JSON 직렬화 실패(`DB_ERROR_DESERIALIZE_FAILED`), SQL 실행 실패(`DB_ERROR_QUERY_FAILED`)
    #[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
    #[tracing::instrument(skip(conn, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
    pub fn create_profile(
        conn: &DbPool,
        profile: &JobProfile,
        trace_id: &str,
    ) -> Result<i64, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        let tech_tags_json =
            serialize_string_vec(&profile.tech_tags, "tech_tags", &resolved_trace_id)?;
        let search_keywords_json =
            serialize_string_vec(&profile.search_keywords, "search_keywords", &resolved_trace_id)?;
        let blacklist_keywords_json = serialize_string_vec(
            &profile.blacklist_keywords,
            "blacklist_keywords",
            &resolved_trace_id,
        )?;
        // SQLite에는 불리언 전용 타입이 없으므로 INTEGER(1/0)로 명시 변환합니다.
        let is_active_int: i64 = i64::from(profile.is_active);

        let career_min_int: i64 = i64::from(profile.career_filter.career_min.min(20));
        let career_max_int: Option<i64> = profile
            .career_filter
            .career_max
            .map(|v| i64::from(v.clamp(1, 20)));
        let include_newbie_int: i64 = i64::from(profile.career_filter.include_newbie);
        let include_irrelevant_int: i64 = i64::from(profile.career_filter.include_irrelevant);
        let requires_tech_stack_int: i64 = i64::from(profile.requires_tech_stack);

        let sql = "INSERT INTO job_profiles (profile_name, portfolio_url, tech_tags, search_keywords, blacklist_keywords, saramin_resume_title, jobkorea_resume_title, incruit_resume_title, career_min, career_max, include_newbie, include_irrelevant, requires_tech_stack, is_active) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)";
        log_sql(
            &resolved_trace_id,
            sql,
            &[
                &profile.profile_name,
                &profile.portfolio_url,
                &tech_tags_json,
                &search_keywords_json,
                &blacklist_keywords_json,
                &profile.saramin_resume_title,
                &profile.jobkorea_resume_title,
                &profile.incruit_resume_title,
                &career_min_int,
                &career_max_int,
                &include_newbie_int,
                &include_irrelevant_int,
                &requires_tech_stack_int,
                &is_active_int,
            ],
        );

        let guard = lock_conn(conn, &resolved_trace_id)?;
        guard
            .execute(
                sql,
                rusqlite::params![
                    &profile.profile_name,
                    &profile.portfolio_url,
                    &tech_tags_json,
                    &search_keywords_json,
                    &blacklist_keywords_json,
                    &profile.saramin_resume_title,
                    &profile.jobkorea_resume_title,
                    &profile.incruit_resume_title,
                    career_min_int,
                    career_max_int,
                    include_newbie_int,
                    include_irrelevant_int,
                    requires_tech_stack_int,
                    is_active_int,
                ],
            )
            .map_err(|err| {
                db_query_error(
                    format!("직무 프로필 생성에 실패했습니다: {err}"),
                    &resolved_trace_id,
                    err,
                )
            })?;

        Ok(guard.last_insert_rowid())
    }

    /// 기본 키(`id`)로 단건 지원 직무 프로필을 조회합니다.
    ///
    /// - 목적: 존재하는 프로필은 JSON 배열 및 불리언 복원 후 `Some(JobProfile)`로, 없으면 `None`으로 반환합니다.
    /// - 입력/인자: `conn` - 공유 DB 연결 풀, `id` - 조회할 프로필 ID, `trace_id` - 분산 추적 식별자
    /// - 반환값: 조회 결과 `Option<JobProfile>`
    /// - 에러: 락 실패(`DB_ERROR_CONNECTION_FAILED`), SQL 실패(`DB_ERROR_QUERY_FAILED`), JSON 파싱 실패(`DB_ERROR_DESERIALIZE_FAILED`)
    #[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
    #[tracing::instrument(skip(conn, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
    pub fn get_profile_by_id(
        conn: &DbPool,
        id: i64,
        trace_id: &str,
    ) -> Result<Option<JobProfile>, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        let sql = "SELECT id, profile_name, portfolio_url, tech_tags, search_keywords, blacklist_keywords, saramin_resume_title, jobkorea_resume_title, incruit_resume_title, career_min, career_max, include_newbie, include_irrelevant, requires_tech_stack, is_active, created_at, updated_at FROM job_profiles WHERE id = ?1";
        log_sql(&resolved_trace_id, sql, &[&id]);

        let guard = lock_conn(conn, &resolved_trace_id)?;
        let raw_row = guard
            .query_row(sql, rusqlite::params![id], extract_raw_profile)
            .optional()
            .map_err(|err| {
                db_query_error(
                    format!("직무 프로필(id={id}) 조회에 실패했습니다: {err}"),
                    &resolved_trace_id,
                    err,
                )
            })?;

        raw_row
            .map(|row| map_raw_profile(row, &resolved_trace_id))
            .transpose()
    }

    /// 기본 키(`id`)로 지원 직무 프로필을 조회하며, 레코드가 없으면 `DB_WARN_NOT_FOUND`를 반환합니다.
    ///
    /// - 목적: 대상 프로필이 반드시 존재해야 하는 서비스/지원 파이프라인 호출에서 일관된 미존재 경고를 제공합니다.
    /// - 입력/인자: `conn` - 공유 DB 연결 풀, `id` - 조회할 프로필 ID, `trace_id` - 분산 추적 식별자
    /// - 반환값: 조회된 `JobProfile`
    /// - 에러: 미존재 시 `DB_WARN_NOT_FOUND`, 기타 DB/역직렬화 오류 시 해당 `AppError`
    #[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
    #[tracing::instrument(skip(conn, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
    pub fn get_profile_by_id_or_not_found(
        conn: &DbPool,
        id: i64,
        trace_id: &str,
    ) -> Result<JobProfile, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        Self::get_profile_by_id(conn, id, &resolved_trace_id)?.ok_or_else(|| {
            db_not_found(
                format!("직무 프로필(id={id})을 찾을 수 없습니다."),
                &resolved_trace_id,
            )
        })
    }

    /// 활성 상태(`is_active = 1`)인 모든 직무 프로필을 `id` 오름차순으로 조회합니다.
    ///
    /// - 목적: 크롤링 및 RRF 매칭 대상이 되는 활성 프로필 목록을 일관된 순서로 제공합니다.
    /// - 입력/인자: `conn` - 공유 DB 연결 풀, `trace_id` - 분산 추적 식별자
    /// - 반환값: 활성 `JobProfile` 벡터
    /// - 에러: 락 실패(`DB_ERROR_CONNECTION_FAILED`), SQL 실패(`DB_ERROR_QUERY_FAILED`), JSON 파싱 실패(`DB_ERROR_DESERIALIZE_FAILED`)
    #[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
    #[tracing::instrument(skip(conn, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
    pub fn get_all_active_profiles(
        conn: &DbPool,
        trace_id: &str,
    ) -> Result<Vec<JobProfile>, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        let sql = "SELECT id, profile_name, portfolio_url, tech_tags, search_keywords, blacklist_keywords, saramin_resume_title, jobkorea_resume_title, incruit_resume_title, career_min, career_max, include_newbie, include_irrelevant, requires_tech_stack, is_active, created_at, updated_at FROM job_profiles WHERE is_active = 1 ORDER BY id ASC";
        let empty_params: [&dyn std::fmt::Debug; 0] = [];
        log_sql(&resolved_trace_id, sql, &empty_params);

        let guard = lock_conn(conn, &resolved_trace_id)?;
        let mut stmt = guard.prepare(sql).map_err(|err| {
            db_query_error(
                format!("활성 직무 프로필 조회 SQL 준비에 실패했습니다: {err}"),
                &resolved_trace_id,
                err,
            )
        })?;

        let raw_rows = stmt
            .query_map([], extract_raw_profile)
            .map_err(|err| {
                db_query_error(
                    format!("활성 직무 프로필 조회 실행에 실패했습니다: {err}"),
                    &resolved_trace_id,
                    err,
                )
            })?
            .collect::<Result<Vec<RawProfileTuple>, rusqlite::Error>>()
            .map_err(|err| {
                db_query_error(
                    format!("활성 직무 프로필 행 매핑에 실패했습니다: {err}"),
                    &resolved_trace_id,
                    err,
                )
            })?;

        raw_rows
            .into_iter()
            .map(|row| map_raw_profile(row, &resolved_trace_id))
            .collect()
    }

    /// 기존 지원 직무 프로필의 속성과 `updated_at` 타임스탬프를 갱신합니다.
    ///
    /// - 목적: 프로필 이름, 포트폴리오 URL, JSON 태그/키워드, 플랫폼별 이력서 제목 및 활성 여부를 수정합니다.
    /// - 입력/인자: `conn` - 공유 DB 연결 풀, `profile` - `id`가 포함된 수정할 프로필 참조, `trace_id` - 분산 추적 식별자
    /// - 반환값: 수정 성공 시 `Ok(())`
    /// - 에러: `profile.id`가 `None`이거나 대상 행이 없으면 `DB_WARN_NOT_FOUND`, JSON/SQL 오류 시 해당 `AppError`
    #[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
    #[tracing::instrument(skip(conn, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
    pub fn update_profile(
        conn: &DbPool,
        profile: &JobProfile,
        trace_id: &str,
    ) -> Result<(), AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        let Some(profile_id) = profile.id else {
            return Err(db_not_found(
                "수정할 직무 프로필의 id가 지정되지 않았습니다.",
                &resolved_trace_id,
            ));
        };

        let tech_tags_json =
            serialize_string_vec(&profile.tech_tags, "tech_tags", &resolved_trace_id)?;
        let search_keywords_json =
            serialize_string_vec(&profile.search_keywords, "search_keywords", &resolved_trace_id)?;
        let blacklist_keywords_json = serialize_string_vec(
            &profile.blacklist_keywords,
            "blacklist_keywords",
            &resolved_trace_id,
        )?;
        let is_active_int: i64 = i64::from(profile.is_active);

        let career_min_int: i64 = i64::from(profile.career_filter.career_min.min(20));
        let career_max_int: Option<i64> = profile
            .career_filter
            .career_max
            .map(|v| i64::from(v.clamp(1, 20)));
        let include_newbie_int: i64 = i64::from(profile.career_filter.include_newbie);
        let include_irrelevant_int: i64 = i64::from(profile.career_filter.include_irrelevant);
        let requires_tech_stack_int: i64 = i64::from(profile.requires_tech_stack);

        let sql = "UPDATE job_profiles SET profile_name = ?1, portfolio_url = ?2, tech_tags = ?3, search_keywords = ?4, blacklist_keywords = ?5, saramin_resume_title = ?6, jobkorea_resume_title = ?7, incruit_resume_title = ?8, career_min = ?9, career_max = ?10, include_newbie = ?11, include_irrelevant = ?12, requires_tech_stack = ?13, is_active = ?14, updated_at = CURRENT_TIMESTAMP WHERE id = ?15";
        log_sql(
            &resolved_trace_id,
            sql,
            &[
                &profile.profile_name,
                &profile.portfolio_url,
                &tech_tags_json,
                &search_keywords_json,
                &blacklist_keywords_json,
                &profile.saramin_resume_title,
                &profile.jobkorea_resume_title,
                &profile.incruit_resume_title,
                &career_min_int,
                &career_max_int,
                &include_newbie_int,
                &include_irrelevant_int,
                &requires_tech_stack_int,
                &is_active_int,
                &profile_id,
            ],
        );

        let guard = lock_conn(conn, &resolved_trace_id)?;
        let rows_affected = guard
            .execute(
                sql,
                rusqlite::params![
                    &profile.profile_name,
                    &profile.portfolio_url,
                    &tech_tags_json,
                    &search_keywords_json,
                    &blacklist_keywords_json,
                    &profile.saramin_resume_title,
                    &profile.jobkorea_resume_title,
                    &profile.incruit_resume_title,
                    career_min_int,
                    career_max_int,
                    include_newbie_int,
                    include_irrelevant_int,
                    requires_tech_stack_int,
                    is_active_int,
                    profile_id,
                ],
            )
            .map_err(|err| {
                db_query_error(
                    format!("직무 프로필(id={profile_id}) 수정에 실패했습니다: {err}"),
                    &resolved_trace_id,
                    err,
                )
            })?;

        if rows_affected == 0 {
            return Err(db_not_found(
                format!("수정 대상 직무 프로필(id={profile_id})을 찾을 수 없습니다."),
                &resolved_trace_id,
            ));
        }

        Ok(())
    }

    /// 기본 키(`id`)에 해당하는 직무 프로필을 삭제합니다.
    ///
    /// - 목적: 프로필 삭제 시 미지원 공고(`status != 'APPLIED'`)는 일괄 삭제하고, 이미 지원한 공고(`status = 'APPLIED'`)만 `ON DELETE SET NULL`로 보존합니다.
    /// - 입력/인자: `conn` - 공유 DB 연결 풀, `id` - 삭제할 프로필 ID, `trace_id` - 분산 추적 식별자
    /// - 반환값: 삭제 성공 시 `Ok(())`
    /// - 에러: 삭제된 행이 0건이면 `DB_WARN_NOT_FOUND`, SQL 오류 시 `DB_ERROR_QUERY_FAILED`
    #[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
    #[tracing::instrument(skip(conn, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
    pub fn delete_profile(conn: &DbPool, id: i64, trace_id: &str) -> Result<(), AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        let delete_postings_sql =
            "DELETE FROM job_postings WHERE profile_id = ?1 AND status != 'APPLIED'";
        log_sql(&resolved_trace_id, delete_postings_sql, &[&id]);

        let sql = "DELETE FROM job_profiles WHERE id = ?1";
        log_sql(&resolved_trace_id, sql, &[&id]);

        let guard = lock_conn(conn, &resolved_trace_id)?;
        guard
            .execute(delete_postings_sql, rusqlite::params![id])
            .map_err(|err| {
                db_query_error(
                    format!("직무 프로필(id={id})의 미지원 공고 정리에 실패했습니다: {err}"),
                    &resolved_trace_id,
                    err,
                )
            })?;

        let rows_affected = guard
            .execute(sql, rusqlite::params![id])
            .map_err(|err| {
                db_query_error(
                    format!("직무 프로필(id={id}) 삭제에 실패했습니다: {err}"),
                    &resolved_trace_id,
                    err,
                )
            })?;

        if rows_affected == 0 {
            return Err(db_not_found(
                format!("삭제 대상 직무 프로필(id={id})을 찾을 수 없습니다."),
                &resolved_trace_id,
            ));
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repositories::open_in_memory_pool;
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::EnvFilter;

    /// 테스트용 샘플 `JobProfile` 엔티티를 생성합니다.
    ///
    /// - 목적: 반복되는 프로필 CRUD 테스트 픽스처 구성을 단순화합니다.
    /// - 입력/인자: `name` - 프로필 표시 이름, `is_active` - 활성 여부
    /// - 반환값: 신규 생성용 `JobProfile` (`id = None`)
    /// - 에러: 없음
    fn sample_profile(name: &str, is_active: bool) -> JobProfile {
        JobProfile {
            id: None,
            profile_name: name.to_string(),
            portfolio_url: "https://github.com/jobpilot-user".to_string(),
            tech_tags: vec!["Rust".to_string(), "Go".to_string()],
            search_keywords: vec!["백엔드".to_string(), "시스템 엔지니어".to_string()],
            blacklist_keywords: Vec::new(),
            saramin_resume_title: Some("러스트 백엔드 이력서".to_string()),
            jobkorea_resume_title: Some("Rust/Go 서버 개발자".to_string()),
            incruit_resume_title: None,
            career_filter: CareerFilter::default(),
            requires_tech_stack: true,
            is_active,
            created_at: None,
            updated_at: None,
        }
    }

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

    /// 시나리오 2: `JobProfile` 생성 시 `tech_tags`(`["Rust", "Go"]`)와 `search_keywords`가 DB에 JSON 문자열로 저장되고 조회 시 `Vec<String>`으로 무결하게 복원되는지 검증합니다.
    ///
    /// - 목적: JSON 직렬화/역직렬화 왕복 및 `is_active` 불리언 매핑 정확성을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_profile_create_and_get_json_roundtrip() {
        let pool = open_in_memory_pool("profile-roundtrip-init").expect("인메모리 풀 생성 실패");
        let profile = sample_profile("백엔드 Rust/Go 개발자", true);

        let inserted_id = ProfileRepository::create_profile(&pool, &profile, "trace-create-01")
            .expect("프로필 생성은 성공해야 합니다");
        assert!(inserted_id > 0);

        // 실제 DB 컬럼에 JSON 문자열과 정수 1이 저장되었는지 원시 SQL로 직접 검증합니다.
        {
            let guard = lock_conn(&pool, "verify-raw").expect("락 획득 실패");
            let (raw_tags, raw_keywords, raw_active): (String, String, i64) = guard
                .query_row(
                    "SELECT tech_tags, search_keywords, is_active FROM job_profiles WHERE id = ?1",
                    [inserted_id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .expect("원시 프로필 행 조회 실패");
            assert_eq!(raw_tags, r#"["Rust","Go"]"#);
            assert_eq!(raw_keywords, r#"["백엔드","시스템 엔지니어"]"#);
            assert_eq!(raw_active, 1);
        }

        let loaded = ProfileRepository::get_profile_by_id(&pool, inserted_id, "trace-get-01")
            .expect("프로필 조회는 성공해야 합니다")
            .expect("방금 생성한 프로필이 존재해야 합니다");

        assert_eq!(loaded.id, Some(inserted_id));
        assert_eq!(loaded.profile_name, "백엔드 Rust/Go 개발자");
        assert_eq!(loaded.portfolio_url, "https://github.com/jobpilot-user");
        assert_eq!(loaded.tech_tags, vec!["Rust", "Go"]);
        assert_eq!(loaded.search_keywords, vec!["백엔드", "시스템 엔지니어"]);
        assert_eq!(
            loaded.saramin_resume_title.as_deref(),
            Some("러스트 백엔드 이력서")
        );
        assert_eq!(
            loaded.jobkorea_resume_title.as_deref(),
            Some("Rust/Go 서버 개발자")
        );
        assert!(loaded.incruit_resume_title.is_none());
        assert!(loaded.is_active);
        assert!(loaded.created_at.is_some());
        assert!(loaded.updated_at.is_some());
    }

    /// `get_all_active_profiles`, `update_profile`, `delete_profile` 및 외래키 `ON DELETE SET NULL` 동작과 `DB_WARN_NOT_FOUND` 반환을 검증합니다.
    ///
    /// - 목적: 활성 필터링·정렬, 수정/삭제 0건 경고, 미존재 단건 조회 경고, 연관 공고 외래키 보존을 모두 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_profile_crud_active_filter_fk_set_null_and_not_found() {
        let pool = open_in_memory_pool("profile-crud-init").expect("인메모리 풀 생성 실패");

        let id1 = ProfileRepository::create_profile(
            &pool,
            &sample_profile("활성 프로필 1", true),
            "trace-p1",
        )
        .expect("프로필 1 생성 실패");
        let _id2 = ProfileRepository::create_profile(
            &pool,
            &sample_profile("비활성 프로필 2", false),
            "trace-p2",
        )
        .expect("프로필 2 생성 실패");
        let id3 = ProfileRepository::create_profile(
            &pool,
            &sample_profile("활성 프로필 3", true),
            "trace-p3",
        )
        .expect("프로필 3 생성 실패");

        // get_all_active_profiles는 is_active = 1인 행만 id ASC 순으로 반환해야 합니다.
        let active_profiles = ProfileRepository::get_all_active_profiles(&pool, "trace-active")
            .expect("활성 프로필 목록 조회 실패");
        let active_ids: Vec<Option<i64>> = active_profiles.iter().map(|p| p.id).collect();
        assert_eq!(active_ids, vec![Some(id1), Some(id3)]);

        // update_profile 검증
        let mut updated = active_profiles[0].clone();
        updated.profile_name = "수정된 Rust 프로필".to_string();
        updated.tech_tags = vec!["Rust".to_string(), "Tauri".to_string(), "SQLite".to_string()];
        updated.is_active = false;
        ProfileRepository::update_profile(&pool, &updated, "trace-update")
            .expect("프로필 수정 성공");

        let reloaded = ProfileRepository::get_profile_by_id_or_not_found(&pool, id1, "trace-read")
            .expect("수정된 프로필 조회 성공");
        assert_eq!(reloaded.profile_name, "수정된 Rust 프로필");
        assert_eq!(reloaded.tech_tags, vec!["Rust", "Tauri", "SQLite"]);
        assert!(!reloaded.is_active);

        // id가 None인 프로필 수정 시 DB_WARN_NOT_FOUND 반환
        let mut without_id = sample_profile("ID 없음", true);
        without_id.id = None;
        let none_id_err = ProfileRepository::update_profile(&pool, &without_id, "trace-none-id")
            .expect_err("id가 None이면 실패해야 합니다");
        assert_eq!(none_id_err.to_response().code, "DB_WARN_NOT_FOUND");
        assert_eq!(none_id_err.to_response().trace_id, "trace-none-id");

        // 존재하지 않는 id 수정 시 DB_WARN_NOT_FOUND 반환
        let mut missing_id = sample_profile("미존재 ID", true);
        missing_id.id = Some(99999);
        let missing_update_err =
            ProfileRepository::update_profile(&pool, &missing_id, "trace-missing-upd")
                .expect_err("미존재 id 수정은 실패해야 합니다");
        assert_eq!(missing_update_err.to_response().code, "DB_WARN_NOT_FOUND");

        // 연관 job_postings 행(미지원 NEW 1건, 지원완료 APPLIED 1건) 삽입 후 delete_profile 실행 시
        // 미지원 공고는 삭제되고 APPLIED 공고만 profile_id가 NULL로 보존되는지 확인
        {
            let guard = lock_conn(&pool, "fk-insert").expect("락 획득 실패");
            guard
                .execute(
                    "INSERT INTO job_postings (platform, external_id, profile_id, company_name, title, detail_url, status) VALUES ('SARAMIN', 'ext-fk-new', ?1, '테스트회사', '미지원 공고', 'https://example.com/1', 'NEW')",
                    [id1],
                )
                .expect("미지원 연관 공고 삽입 실패");
            guard
                .execute(
                    "INSERT INTO job_postings (platform, external_id, profile_id, company_name, title, detail_url, status) VALUES ('SARAMIN', 'ext-fk-1', ?1, '테스트회사', '지원완료 공고', 'https://example.com/2', 'APPLIED')",
                    [id1],
                )
                .expect("지원완료 연관 공고 삽입 실패");
        }

        ProfileRepository::delete_profile(&pool, id1, "trace-delete")
            .expect("존재하는 프로필 삭제는 성공해야 합니다");

        {
            let guard = lock_conn(&pool, "fk-check").expect("락 획득 실패");
            let new_remaining: i64 = guard
                .query_row(
                    "SELECT COUNT(*) FROM job_postings WHERE platform = 'SARAMIN' AND external_id = 'ext-fk-new'",
                    [],
                    |row| row.get(0),
                )
                .expect("미지원 공고 조회 실패");
            assert_eq!(
                new_remaining, 0,
                "프로필 삭제 후 미지원(status != 'APPLIED') 공고는 함께 삭제되어야 합니다"
            );

            let linked_profile_id: Option<i64> = guard
                .query_row(
                    "SELECT profile_id FROM job_postings WHERE platform = 'SARAMIN' AND external_id = 'ext-fk-1'",
                    [],
                    |row| row.get(0),
                )
                .expect("연관 공고 조회 실패");
            assert!(
                linked_profile_id.is_none(),
                "프로필 삭제 후 APPLIED 공고의 profile_id는 ON DELETE SET NULL에 의해 NULL이어야 합니다"
            );
        }

        // 삭제된 id 재조회 및 재삭제 시 DB_WARN_NOT_FOUND 반환
        assert!(
            ProfileRepository::get_profile_by_id(&pool, id1, "trace-after-del")
                .expect("단건 Option 조회는 성공해야 합니다")
                .is_none()
        );
        let not_found_err = ProfileRepository::get_profile_by_id_or_not_found(&pool, id1, "")
            .expect_err("삭제된 프로필 필수 조회는 실패해야 합니다");
        let not_found_resp = not_found_err.to_response();
        assert_eq!(not_found_resp.code, "DB_WARN_NOT_FOUND");
        assert_eq!(not_found_resp.trace_id.len(), 36);

        let delete_missing_err = ProfileRepository::delete_profile(&pool, 99999, "trace-del-miss")
            .expect_err("미존재 프로필 삭제는 실패해야 합니다");
        assert_eq!(delete_missing_err.to_response().code, "DB_WARN_NOT_FOUND");
        assert_eq!(delete_missing_err.to_response().trace_id, "trace-del-miss");
    }

    /// DB 내 `tech_tags` 또는 `search_keywords` 컬럼이 손상된 JSON일 때 `DB_ERROR_DESERIALIZE_FAILED`가 반환되는지 검증합니다.
    ///
    /// - 목적: 역직렬화 오류 방어 계약을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_profile_corrupted_json_returns_deserialize_failed() {
        let pool = open_in_memory_pool("profile-bad-json").expect("인메모리 풀 생성 실패");
        {
            let guard = lock_conn(&pool, "corrupt-insert").expect("락 획득 실패");
            guard
                .execute(
                    "INSERT INTO job_profiles (profile_name, portfolio_url, tech_tags, search_keywords) VALUES ('손상된 프로필', 'https://example.com', '{not-valid-json', '[]')",
                    [],
                )
                .expect("손상 JSON 테스트 행 삽입 실패");
        }

        let err = ProfileRepository::get_profile_by_id(&pool, 1, "trace-corrupt-json")
            .expect_err("손상된 JSON 조회는 DB_ERROR_DESERIALIZE_FAILED를 반환해야 합니다");
        let resp = err.to_response();
        assert_eq!(resp.code, "DB_ERROR_DESERIALIZE_FAILED");
        assert_eq!(resp.trace_id, "trace-corrupt-json");
    }

    /// 모든 `ProfileRepository` 쿼리 실행 직전 `target: "db::query"` `DEBUG` 로그에 `trace_id`, SQL 전문, 비마스킹 파라미터가 출력되는지 검증합니다.
    ///
    /// - 목적: `TraceIdLayer` + `#[tracing::instrument(skip(conn, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]` 조합이 빈/명시적 `trace_id` 모두에서 패닉 없이 동작하고 SQL 로그를 누락 없이 기록함을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 로그 캡처 또는 포맷 단언 실패 시 패닉
    #[test]
    fn test_profile_repository_emits_unmasked_db_query_debug_logs() {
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

        let pool = open_in_memory_pool("profile-log-init").expect("인메모리 풀 생성 실패");

        tracing::subscriber::with_default(subscriber, || {
            tracing::callsite::rebuild_interest_cache();
            let created_id = ProfileRepository::create_profile(
                &pool,
                &sample_profile("로그 검증 프로필", true),
                "trace-sql-log-01",
            )
            .expect("명시적 trace_id 생성 실패");

            // 빈 trace_id 전달 시에도 TraceIdLayer 패닉 없이 UUID가 자동 생성되어 기록되어야 합니다.
            let loaded = ProfileRepository::get_profile_by_id(&pool, created_id, "")
                .expect("빈 trace_id 조회 실패")
                .expect("프로필 존재");
            assert_eq!(loaded.id, Some(created_id));
        });

        let output = String::from_utf8(
            buffer
                .lock()
                .expect("테스트 로그 버퍼 잠금 실패")
                .clone(),
        )
        .expect("로그 출력은 유효한 UTF-8이어야 합니다");

        assert!(
            output.contains("[DEBUG] [db::query] [trace-sql-log-01] Executing SQL"),
            "명시적 trace_id의 db::query DEBUG 로그가 누락되었습니다:\n{output}"
        );
        assert!(
            output.contains("INSERT INTO job_profiles"),
            "SQL 전문이 로그에 포함되어야 합니다:\n{output}"
        );
        assert!(
            output.contains("로그 검증 프로필") && output.contains(r#"[\"Rust\",\"Go\"]"#),
            "마스킹 없는 바인딩 파라미터가 로그에 포함되어야 합니다:\n{output}"
        );
        assert!(
            output.contains("SELECT id, profile_name") && output.contains("WHERE id = ?1"),
            "SELECT SQL 전문이 로그에 포함되어야 합니다:\n{output}"
        );
        // 두 번째 호출(빈 trace_id)에서도 유효한 UUID v4가 db::query DEBUG 로그에 기록되었는지 확인합니다.
        let select_log_line = output
            .lines()
            .find(|line| line.contains("[DEBUG] [db::query]") && line.contains("WHERE id = ?1"))
            .expect("SELECT db::query DEBUG 로그 라인을 찾을 수 없습니다");
        assert!(
            !select_log_line.contains("[-]")
                && !select_log_line.contains("[None]")
                && !select_log_line.contains("[Empty]"),
            "빈 trace_id 호출에서도 유효한 UUID v4가 기록되어야 합니다: {select_log_line}"
        );

        // #[tracing::instrument(..., ret, err)]가 남기는 [INFO]/return= 종료 로그에도 정규화된 trace_id가 출력되는지 확인합니다.
        let return_regex = regex::Regex::new(
            r"^\[\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}\.\d{3}\] \[INFO\] \[job_pilot::repositories::profile_repository\] \[([^\]]+)\] return=.+$",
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
            "create_profile 및 get_profile_by_id의 return= 종료 로그 2건이 기록되어야 합니다:\n{output}"
        );
        assert_eq!(return_lines[0].1, "trace-sql-log-01");
        assert!(return_lines[0].0.contains("return=1"));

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
