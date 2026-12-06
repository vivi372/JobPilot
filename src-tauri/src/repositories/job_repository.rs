//! 수집된 채용 공고(`job_postings`) 테이블의 Upsert, 조건부 조회, 상태 갱신 및 엔티티 매핑을 담당하는 리포지토리 모듈.

use std::str::FromStr;

use rusqlite::OptionalExtension;

use crate::models::{JobPosting, JobStatus};
use crate::repositories::{
    db_deserialize_error, db_not_found, db_query_error, db_query_validation_error,
    deserialize_string_vec, lock_conn, log_sql, serialize_string_vec, DbPool,
};
use crate::utils::error_util::AppError;
use crate::utils::trace_util;

/// SQLite `job_postings` 테이블 행을 JSON 및 열거형 역직렬화 전 원시 튜플로 표현하기 위한 내부 타입 별칭.
#[allow(clippy::type_complexity)] // models/ 외부에 SQLite 행 구조체 선언을 피하기 위해 튜플 별칭 사용
type RawJobTuple = (
    i64,
    String,
    String,
    Option<i64>,
    String,
    String,
    String,
    Option<String>,
    i32,
    i32,
    Option<String>,
    Option<String>,
    f64,
    i32,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// `job_postings` 테이블 표준 조회 컬럼 목록.
const JOB_SELECT_COLUMNS: &str = "id, platform, external_id, profile_id, company_name, title, detail_url, deadline, applicants_count, is_remote, location, tech_tags, rrf_score, match_score, status, applied_at, created_at, updated_at";

/// SQLite 결과 행(`rusqlite::Row`)에서 원시 공고 컬럼 튜플을 추출합니다.
///
/// - 목적: SQL 조회 실패와 JSON/상태 열거형 역직렬화 실패를 분리해 정확한 에러 코드를 반환할 수 있도록 합니다.
/// - 입력/인자: `row` - SQLite 쿼리 결과 행 참조
/// - 반환값: 원시 컬럼 값이 담긴 `RawJobTuple`
/// - 에러: 컬럼 타입 불일치 또는 인덱스 오류 시 `rusqlite::Error`
fn extract_raw_job(row: &rusqlite::Row<'_>) -> Result<RawJobTuple, rusqlite::Error> {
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
        row.get(17)?,
    ))
}

/// 원시 행 튜플을 JSON 역직렬화 및 `JobStatus` 파싱을 거쳐 `JobPosting` 엔티티로 변환합니다.
///
/// - 목적: `tech_tags` JSON 문자열과 `status` 문자열을 타입 안전한 도메인 타입으로 복원합니다.
/// - 입력/인자: `raw` - 원시 공고 컬럼 튜플, `trace_id` - 정규화된 추적 식별자
/// - 반환값: 복원된 `JobPosting`
/// - 에러: `tech_tags` JSON 파싱 실패 또는 미정의 `JobStatus` 문자열 발견 시 `DB_ERROR_DESERIALIZE_FAILED`
#[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
fn map_raw_job(raw: RawJobTuple, trace_id: &str) -> Result<JobPosting, AppError> {
    let (
        id,
        platform,
        external_id,
        profile_id,
        company_name,
        title,
        detail_url,
        deadline,
        applicants_count,
        is_remote,
        location,
        tech_tags_json,
        rrf_score,
        match_score,
        status_raw,
        applied_at,
        created_at,
        updated_at,
    ) = raw;

    let tech_tags = deserialize_string_vec(tech_tags_json, "tech_tags", trace_id)?;
    let status = JobStatus::from_str(&status_raw)
        .map_err(|err| db_deserialize_error(err, trace_id))?;

    Ok(JobPosting {
        id: Some(id),
        platform,
        external_id,
        profile_id,
        company_name,
        title,
        detail_url,
        deadline,
        applicants_count,
        is_remote,
        location,
        tech_tags,
        rrf_score,
        match_score,
        status,
        applied_at,
        created_at,
        updated_at,
    })
}

/// `get_job_postings`의 `order_by` 매개변수를 SQL 인젝션 방어용 화이트리스트로 검증하고 안전한 `ORDER BY` 절로 매핑합니다.
///
/// - 목적: 외부 입력 정렬 키를 허용된 정적 SQL 정렬 식에만 매핑해 동적 쿼리의 SQL 인젝션을 차단합니다.
/// - 입력/인자: `order_by` - 선택적 정렬 키 문자열, `trace_id` - 정규화된 추적 식별자
/// - 반환값: 검증된 정적 `ORDER BY` 절 문자열 슬라이스
/// - 에러: 허용되지 않은 정렬 키 전달 시 `DB_ERROR_QUERY_FAILED`
#[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
fn resolve_order_by_clause(order_by: Option<&str>, trace_id: &str) -> Result<&'static str, AppError> {
    match order_by {
        None | Some("RRF_DESC") | Some("rrf_score") | Some("rrf_score_desc") => {
            Ok("rrf_score DESC, id DESC")
        }
        Some("MATCH_SCORE_DESC") | Some("match_score") | Some("match_score_desc") => {
            Ok("match_score DESC, rrf_score DESC, id DESC")
        }
        Some("CREATED_AT_DESC") | Some("created_at") | Some("created_at_desc") => {
            Ok("created_at DESC, id DESC")
        }
        Some("DEADLINE_ASC") | Some("deadline") | Some("deadline_asc") => {
            Ok("deadline ASC, rrf_score DESC, id DESC")
        }
        Some("APPLICANTS_ASC") | Some("applicants_count") | Some("applicants_count_asc") => {
            Ok("applicants_count ASC, rrf_score DESC, id DESC")
        }
        Some(other) => Err(db_query_validation_error(
            format!("허용되지 않은 공고 정렬 기준(order_by)입니다: '{other}'"),
            trace_id,
        )),
    }
}

/// 일괄 공고 Upsert 실행 집계 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)] // Task 05(CrawlService 일괄 저장) 및 통합 테스트에서 사용 예정
pub struct BatchUpsertOutcome {
    /// 신규 삽입된 행 수.
    pub inserted_count: usize,
    /// 기존 행 중 `status != 'APPLIED'`여서 갱신된 행 수.
    pub updated_count: usize,
    /// 기존 행이 `status == 'APPLIED'`여서 덮어쓰기가 차단·보존된 행 수.
    pub preserved_applied_count: usize,
    /// 처리된 각 공고의 실제 SQLite `id` 목록.
    pub persisted_ids: Vec<i64>,
}

/// 수집된 채용 공고(`job_postings`) 영속화 전담 리포지토리.
#[allow(dead_code)] // Task 05~08 공고 수집·랭킹·세션 연동 서비스 및 IPC 계층에서 사용 예정
pub struct JobRepository;

#[allow(dead_code)] // Task 05~08 공고 수집·랭킹·세션 연동 서비스 및 IPC 계층에서 사용 예정
impl JobRepository {
    /// 채용 공고를 `(platform, external_id)` 복합 고유 키 기준으로 Upsert하고 저장된 행의 `id`를 반환합니다.
    ///
    /// - 목적: 신규 공고는 삽입하고 기존 공고는 최신 메타데이터와 RRF 점수로 갱신하되, 이미 `APPLIED` 상태인 공고는 덮어쓰기로부터 보호합니다.
    /// - 입력/인자: `conn` - 공유 DB 연결 풀, `job` - 저장 또는 갱신할 공고 엔티티 참조, `trace_id` - 분산 추적 식별자
    /// - 반환값: 삽입 또는 기존 유지/갱신된 행의 `id` (`i64`)
    /// - 에러: 락 실패(`DB_ERROR_CONNECTION_FAILED`), JSON 직렬화 실패(`DB_ERROR_DESERIALIZE_FAILED`), SQL 실패(`DB_ERROR_QUERY_FAILED`)
    #[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
    #[tracing::instrument(skip(conn, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
    pub fn upsert_job_posting(
        conn: &DbPool,
        job: &JobPosting,
        trace_id: &str,
    ) -> Result<i64, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        let tech_tags_json =
            serialize_string_vec(&job.tech_tags, "tech_tags", &resolved_trace_id)?;
        let status_str = job.status.as_str();

        let upsert_sql = "INSERT INTO job_postings (platform, external_id, profile_id, company_name, title, detail_url, deadline, applicants_count, is_remote, location, tech_tags, rrf_score, match_score, status, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, CURRENT_TIMESTAMP) ON CONFLICT(platform, external_id) DO UPDATE SET company_name = excluded.company_name, title = excluded.title, detail_url = excluded.detail_url, deadline = excluded.deadline, applicants_count = excluded.applicants_count, is_remote = excluded.is_remote, location = excluded.location, tech_tags = excluded.tech_tags, rrf_score = excluded.rrf_score, match_score = excluded.match_score, updated_at = CURRENT_TIMESTAMP WHERE job_postings.status != 'APPLIED'";

        log_sql(
            &resolved_trace_id,
            upsert_sql,
            &[
                &job.platform,
                &job.external_id,
                &job.profile_id,
                &job.company_name,
                &job.title,
                &job.detail_url,
                &job.deadline,
                &job.applicants_count,
                &job.is_remote,
                &job.location,
                &tech_tags_json,
                &job.rrf_score,
                &job.match_score,
                &status_str,
            ],
        );

        let guard = lock_conn(conn, &resolved_trace_id)?;
        guard
            .execute(
                upsert_sql,
                rusqlite::params![
                    &job.platform,
                    &job.external_id,
                    job.profile_id,
                    &job.company_name,
                    &job.title,
                    &job.detail_url,
                    &job.deadline,
                    job.applicants_count,
                    job.is_remote,
                    &job.location,
                    &tech_tags_json,
                    job.rrf_score,
                    job.match_score,
                    status_str,
                ],
            )
            .map_err(|err| {
                db_query_error(
                    format!(
                        "채용 공고 Upsert(platform={}, external_id={})에 실패했습니다: {err}",
                        job.platform, job.external_id
                    ),
                    &resolved_trace_id,
                    err,
                )
            })?;

        // ON CONFLICT DO UPDATE 또는 WHERE job_postings.status != 'APPLIED'로 갱신이 생략된 경우에도
        // last_insert_rowid()에 의존하지 않고 실제 저장된 행 ID를 정확히 조회해 반환합니다.
        let select_id_sql = "SELECT id FROM job_postings WHERE platform = ?1 AND external_id = ?2";
        log_sql(
            &resolved_trace_id,
            select_id_sql,
            &[&job.platform, &job.external_id],
        );

        let persisted_id: i64 = guard
            .query_row(
                select_id_sql,
                rusqlite::params![&job.platform, &job.external_id],
                |row| row.get(0),
            )
            .map_err(|err| {
                db_query_error(
                    format!(
                        "Upsert 이후 공고 ID(platform={}, external_id={}) 조회에 실패했습니다: {err}",
                        job.platform, job.external_id
                    ),
                    &resolved_trace_id,
                    err,
                )
            })?;

        Ok(persisted_id)
    }

    /// 다수의 채용 공고를 단일 SQLite 트랜잭션 내에서 일괄 Upsert하고 삽입·갱신·`APPLIED` 보존 건수를 정확히 집계합니다.
    ///
    /// - 목적: 각 공고의 기존 존재 여부와 `status`를 사전 확인한 뒤 `ON CONFLICT(platform, external_id)` Upsert를 수행해 `inserted_count`, `updated_count`, `preserved_applied_count`, `persisted_ids`를 원자적으로 산출합니다.
    /// - 입력/인자: `conn` - 공유 DB 연결 풀, `jobs` - 저장 또는 갱신할 공고 슬라이스, `trace_id` - 분산 추적 식별자
    /// - 반환값: 삽입·갱신·보존 집계와 실제 DB `id` 목록이 담긴 `BatchUpsertOutcome`
    /// - 에러: 락 실패(`DB_ERROR_CONNECTION_FAILED`), JSON 직렬화 실패(`DB_ERROR_DESERIALIZE_FAILED`), 트랜잭션·SQL 실패(`DB_ERROR_QUERY_FAILED`, 발생 시 전체 롤백)
    #[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
    #[tracing::instrument(skip(conn, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
    pub fn upsert_job_postings_batch(
        conn: &DbPool,
        jobs: &[JobPosting],
        trace_id: &str,
    ) -> Result<BatchUpsertOutcome, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        if jobs.is_empty() {
            return Ok(BatchUpsertOutcome {
                inserted_count: 0,
                updated_count: 0,
                preserved_applied_count: 0,
                persisted_ids: Vec::new(),
            });
        }

        let guard = lock_conn(conn, &resolved_trace_id)?;
        // 부분 실패 시 기존 상태가 오염되지 않도록 단일 트랜잭션으로 묶어 실패 시 자동 롤백합니다.
        let tx = guard.unchecked_transaction().map_err(|err| {
            db_query_error(
                format!("일괄 공고 Upsert 트랜잭션 시작에 실패했습니다: {err}"),
                &resolved_trace_id,
                err,
            )
        })?;

        let precheck_sql =
            "SELECT id, status FROM job_postings WHERE platform = ?1 AND external_id = ?2";
        let upsert_sql = "INSERT INTO job_postings (platform, external_id, profile_id, company_name, title, detail_url, deadline, applicants_count, is_remote, location, tech_tags, rrf_score, match_score, status, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, CURRENT_TIMESTAMP) ON CONFLICT(platform, external_id) DO UPDATE SET company_name = excluded.company_name, title = excluded.title, detail_url = excluded.detail_url, deadline = excluded.deadline, applicants_count = excluded.applicants_count, is_remote = excluded.is_remote, location = excluded.location, tech_tags = excluded.tech_tags, rrf_score = excluded.rrf_score, match_score = excluded.match_score, updated_at = CURRENT_TIMESTAMP WHERE job_postings.status != 'APPLIED'";
        let select_id_sql = "SELECT id FROM job_postings WHERE platform = ?1 AND external_id = ?2";

        let mut inserted_count = 0usize;
        let mut updated_count = 0usize;
        let mut preserved_applied_count = 0usize;
        let mut persisted_ids = Vec::with_capacity(jobs.len());

        for job in jobs {
            // 1단계: 삽입/갱신/APPLIED 보존 분기 집계를 위해 동일 (platform, external_id)의 기존 행 존재 여부를 사전 조회합니다.
            log_sql(
                &resolved_trace_id,
                precheck_sql,
                &[&job.platform, &job.external_id],
            );
            let existing: Option<(i64, String)> = tx
                .query_row(
                    precheck_sql,
                    rusqlite::params![&job.platform, &job.external_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()
                .map_err(|err| {
                    db_query_error(
                        format!(
                            "일괄 Upsert 사전 공고 조회(platform={}, external_id={})에 실패했습니다: {err}",
                            job.platform, job.external_id
                        ),
                        &resolved_trace_id,
                        err,
                    )
                })?;

            // 2단계: 기술 스택 JSON 직렬화 후 ON CONFLICT Upsert 쿼리를 실행합니다(APPLIED 상태는 WHERE 절로 보호).
            let tech_tags_json =
                serialize_string_vec(&job.tech_tags, "tech_tags", &resolved_trace_id)?;
            let status_str = job.status.as_str();

            log_sql(
                &resolved_trace_id,
                upsert_sql,
                &[
                    &job.platform,
                    &job.external_id,
                    &job.profile_id,
                    &job.company_name,
                    &job.title,
                    &job.detail_url,
                    &job.deadline,
                    &job.applicants_count,
                    &job.is_remote,
                    &job.location,
                    &tech_tags_json,
                    &job.rrf_score,
                    &job.match_score,
                    &status_str,
                ],
            );

            let rows_affected = tx
                .execute(
                    upsert_sql,
                    rusqlite::params![
                        &job.platform,
                        &job.external_id,
                        job.profile_id,
                        &job.company_name,
                        &job.title,
                        &job.detail_url,
                        &job.deadline,
                        job.applicants_count,
                        job.is_remote,
                        &job.location,
                        &tech_tags_json,
                        job.rrf_score,
                        job.match_score,
                        status_str,
                    ],
                )
                .map_err(|err| {
                    db_query_error(
                        format!(
                            "일괄 공고 Upsert(platform={}, external_id={})에 실패했습니다: {err}",
                            job.platform, job.external_id
                        ),
                        &resolved_trace_id,
                        err,
                    )
                })?;

            // 3단계: 사전 조회 결과와 실제 영향받은 행 수(rows_affected)를 대조해 통계를 정확히 누적합니다.
            match existing {
                None => {
                    inserted_count += 1;
                    log_sql(
                        &resolved_trace_id,
                        select_id_sql,
                        &[&job.platform, &job.external_id],
                    );
                    let inserted_id: i64 = tx
                        .query_row(
                            select_id_sql,
                            rusqlite::params![&job.platform, &job.external_id],
                            |row| row.get(0),
                        )
                        .map_err(|err| {
                            db_query_error(
                                format!(
                                    "일괄 Upsert 이후 신규 공고 ID(platform={}, external_id={}) 조회에 실패했습니다: {err}",
                                    job.platform, job.external_id
                                ),
                                &resolved_trace_id,
                                err,
                            )
                        })?;
                    persisted_ids.push(inserted_id);
                }
                Some((existing_id, _)) => {
                    if rows_affected > 0 {
                        updated_count += 1;
                    } else {
                        preserved_applied_count += 1;
                    }
                    persisted_ids.push(existing_id);
                }
            }
        }

        tx.commit().map_err(|err| {
            db_query_error(
                format!("일괄 공고 Upsert 트랜잭션 커밋에 실패했습니다: {err}"),
                &resolved_trace_id,
                err,
            )
        })?;

        Ok(BatchUpsertOutcome {
            inserted_count,
            updated_count,
            preserved_applied_count,
            persisted_ids,
        })
    }

    /// 다중 필터(`profile_id`, `platform`, `status`)와 화이트리스트 기반 정렬(`order_by`)로 공고 목록을 조회합니다.
    ///
    /// - 목적: 대시보드 및 공고 피드에서 프로필·플랫폼·지원 상태별로 정렬된 공고 목록을 제공합니다.
    /// - 입력/인자: `conn` - 공유 DB 연결 풀, `profile_id` - 프로필 필터, `platform` - 플랫폼 필터, `status` - 상태 필터, `order_by` - 정렬 키, `trace_id` - 분산 추적 식별자
    /// - 반환값: 조건에 일치하는 `JobPosting` 벡터
    /// - 에러: 허용되지 않은 `order_by` 시 `DB_ERROR_QUERY_FAILED`, 역직렬화 실패 시 `DB_ERROR_DESERIALIZE_FAILED`, SQL/락 오류 시 해당 `AppError`
    #[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
    #[tracing::instrument(skip(conn, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
    pub fn get_job_postings(
        conn: &DbPool,
        profile_id: Option<i64>,
        platform: Option<&str>,
        status: Option<JobStatus>,
        order_by: Option<&str>,
        trace_id: &str,
    ) -> Result<Vec<JobPosting>, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        let order_clause = resolve_order_by_clause(order_by, &resolved_trace_id)?;

        let mut sql = format!("SELECT {JOB_SELECT_COLUMNS} FROM job_postings WHERE 1 = 1");
        let mut params: Vec<rusqlite::types::Value> = Vec::new();

        if let Some(pid) = profile_id {
            params.push(rusqlite::types::Value::Integer(pid));
            sql.push_str(&format!(" AND profile_id = ?{}", params.len()));
        }
        if let Some(plat) = platform {
            params.push(rusqlite::types::Value::Text(plat.to_string()));
            sql.push_str(&format!(" AND platform = ?{}", params.len()));
        }
        if let Some(st) = status {
            params.push(rusqlite::types::Value::Text(st.as_str().to_string()));
            sql.push_str(&format!(" AND status = ?{}", params.len()));
        }

        sql.push_str(" ORDER BY ");
        sql.push_str(order_clause);

        let debug_params: Vec<&dyn std::fmt::Debug> =
            params.iter().map(|v| v as &dyn std::fmt::Debug).collect();
        log_sql(&resolved_trace_id, &sql, &debug_params);

        let guard = lock_conn(conn, &resolved_trace_id)?;
        let mut stmt = guard.prepare(&sql).map_err(|err| {
            db_query_error(
                format!("공고 목록 조회 SQL 준비에 실패했습니다: {err}"),
                &resolved_trace_id,
                err,
            )
        })?;

        let raw_rows = stmt
            .query_map(rusqlite::params_from_iter(params.iter()), extract_raw_job)
            .map_err(|err| {
                db_query_error(
                    format!("공고 목록 조회 실행에 실패했습니다: {err}"),
                    &resolved_trace_id,
                    err,
                )
            })?
            .collect::<Result<Vec<RawJobTuple>, rusqlite::Error>>()
            .map_err(|err| {
                db_query_error(
                    format!("공고 목록 행 매핑에 실패했습니다: {err}"),
                    &resolved_trace_id,
                    err,
                )
            })?;

        raw_rows
            .into_iter()
            .map(|row| map_raw_job(row, &resolved_trace_id))
            .collect()
    }

    /// 모든 직무 프로필별 유효 공고 수(`INCRUIT` 및 `PASS` 제외)를 집계해 반환합니다.
    #[allow(clippy::result_large_err)]
    #[tracing::instrument(skip(conn, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
    pub fn get_profile_job_counts(
        conn: &DbPool,
        trace_id: &str,
    ) -> Result<std::collections::HashMap<i64, usize>, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        let sql = "SELECT profile_id, COUNT(*) FROM job_postings WHERE profile_id IS NOT NULL AND platform != 'INCRUIT' AND status != 'PASS' GROUP BY profile_id";
        let empty_params: [&dyn std::fmt::Debug; 0] = [];
        log_sql(&resolved_trace_id, sql, &empty_params);

        let guard = lock_conn(conn, &resolved_trace_id)?;
        let mut stmt = guard.prepare(sql).map_err(|err| {
            db_query_error(
                format!("프로필별 공고 수 집계 SQL 준비에 실패했습니다: {err}"),
                &resolved_trace_id,
                err,
            )
        })?;

        let rows = stmt
            .query_map([], |row| {
                let profile_id: i64 = row.get(0)?;
                let count: i64 = row.get(1)?;
                Ok((profile_id, usize::try_from(count.max(0)).unwrap_or(0)))
            })
            .map_err(|err| {
                db_query_error(
                    format!("프로필별 공고 수 집계 실행에 실패했습니다: {err}"),
                    &resolved_trace_id,
                    err,
                )
            })?;

        let mut counts = std::collections::HashMap::new();
        for row in rows {
            let (profile_id, count) = row.map_err(|err| {
                db_query_error(
                    format!("프로필별 공고 수 집계 행 매핑에 실패했습니다: {err}"),
                    &resolved_trace_id,
                    err,
                )
            })?;
            counts.insert(profile_id, count);
        }

        Ok(counts)
    }

    /// 마감일 경과(`deadline < today`) 및 14일 TTL 만료(`deadline IS NULL`) 미지원 공고를 정리합니다. (`APPLIED` 영구 보존)
    #[allow(clippy::result_large_err)]
    pub fn cleanup_expired_job_postings_conn(
        conn: &rusqlite::Connection,
        today_ymd: &str,
        trace_id: &str,
    ) -> Result<usize, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);

        let expired_deadline_sql = "DELETE FROM job_postings WHERE status != 'APPLIED' AND deadline IS NOT NULL AND length(deadline) = 10 AND deadline LIKE '____-__-__' AND deadline < ?1";
        let deleted_expired = conn
            .execute(expired_deadline_sql, rusqlite::params![today_ymd])
            .map_err(|err| {
                db_query_error(
                    format!("마감일 경과 공고 정리에 실패했습니다: {err}"),
                    &resolved_trace_id,
                    err,
                )
            })?;

        let stale_open_sql = "DELETE FROM job_postings WHERE status != 'APPLIED' AND deadline IS NULL AND datetime(created_at) < datetime('now', '-14 days')";
        let deleted_stale = conn.execute(stale_open_sql, []).map_err(|err| {
            db_query_error(
                format!("만료된 상시 공고(TTL 14일) 정리에 실패했습니다: {err}"),
                &resolved_trace_id,
                err,
            )
        })?;

        let total_deleted = deleted_expired + deleted_stale;
        if total_deleted > 0 {
            tracing::info!(
                trace_id = %resolved_trace_id,
                deleted_expired,
                deleted_stale,
                "만료 공고 자동 정리를 완료했습니다."
            );
        }

        Ok(total_deleted)
    }

    /// 연결 풀을 사용해 마감일 경과 및 14일 TTL 만료 미지원 공고를 정리합니다.
    #[allow(clippy::result_large_err)]
    #[tracing::instrument(skip(conn, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
    pub fn cleanup_expired_job_postings(
        conn: &DbPool,
        trace_id: &str,
    ) -> Result<usize, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());
        let today_ymd = chrono::Local::now().format("%Y-%m-%d").to_string();
        let guard = lock_conn(conn, &resolved_trace_id)?;
        Self::cleanup_expired_job_postings_conn(&guard, &today_ymd, &resolved_trace_id)
    }

    /// 지정한 직무 프로필(`profile_id`)에서 미지원(`NEW`, `VIEWED`) 상태 공고만 일괄 삭제합니다. (`APPLIED`, `PASS` 보존)
    #[allow(clippy::result_large_err)]
    #[tracing::instrument(skip(conn, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
    pub fn clear_new_jobs_for_profile(
        conn: &DbPool,
        profile_id: i64,
        trace_id: &str,
    ) -> Result<usize, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        let sql = "DELETE FROM job_postings WHERE profile_id = ?1 AND status IN ('NEW', 'VIEWED')";
        log_sql(&resolved_trace_id, sql, &[&profile_id]);

        let guard = lock_conn(conn, &resolved_trace_id)?;
        let deleted = guard
            .execute(sql, rusqlite::params![profile_id])
            .map_err(|err| {
                db_query_error(
                    format!("프로필(id={profile_id}) 미열람 공고 정리에 실패했습니다: {err}"),
                    &resolved_trace_id,
                    err,
                )
            })?;

        Ok(deleted)
    }

    /// 공고 ID에 해당하는 레코드의 지원 상태(`status`), `applied_at`, `updated_at`을 갱신합니다.
    ///
    /// - 목적: 사용자의 공고 열람(`VIEWED`), 지원 완료(`APPLIED`), 제외(`PASS`) 및 상태 되돌리기 처리를 영속화합니다.
    /// - 입력/인자: `conn` - 공유 DB 연결 풀, `job_id` - 대상 공고 ID, `status` - 새 상태, `applied_at` - 선택적 지원 일시 문자열, `trace_id` - 분산 추적 식별자
    /// - 반환값: 갱신 성공 시 `Ok(())`
    /// - 에러: 대상 공고가 없으면(`rows_affected == 0`) `DB_WARN_NOT_FOUND`, SQL/락 오류 시 해당 `AppError`
    #[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
    #[tracing::instrument(skip(conn, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
    pub fn update_job_status(
        conn: &DbPool,
        job_id: i64,
        status: JobStatus,
        applied_at: Option<&str>,
        trace_id: &str,
    ) -> Result<(), AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        let status_str = status.as_str();
        let guard = lock_conn(conn, &resolved_trace_id)?;

        let rows_affected = match applied_at {
            Some(ts) => {
                let sql = "UPDATE job_postings SET status = ?1, applied_at = ?2, updated_at = CURRENT_TIMESTAMP WHERE id = ?3";
                log_sql(&resolved_trace_id, sql, &[&status_str, &ts, &job_id]);
                guard
                    .execute(sql, rusqlite::params![status_str, ts, job_id])
                    .map_err(|err| {
                        db_query_error(
                            format!("공고(id={job_id}) 상태 갱신에 실패했습니다: {err}"),
                            &resolved_trace_id,
                            err,
                        )
                    })?
            }
            None if status == JobStatus::APPLIED => {
                // APPLIED 상태로 전환 시 기존 applied_at이 없으면 현재 시각을 자동 기록합니다.
                let sql = "UPDATE job_postings SET status = ?1, applied_at = COALESCE(applied_at, CURRENT_TIMESTAMP), updated_at = CURRENT_TIMESTAMP WHERE id = ?2";
                log_sql(&resolved_trace_id, sql, &[&status_str, &job_id]);
                guard
                    .execute(sql, rusqlite::params![status_str, job_id])
                    .map_err(|err| {
                        db_query_error(
                            format!("공고(id={job_id}) 상태 갱신에 실패했습니다: {err}"),
                            &resolved_trace_id,
                            err,
                        )
                    })?
            }
            None => {
                // APPLIED 이외의 상태로 전환하면서 applied_at을 명시하지 않으면 지원 일시를 초기화합니다.
                let sql = "UPDATE job_postings SET status = ?1, applied_at = NULL, updated_at = CURRENT_TIMESTAMP WHERE id = ?2";
                log_sql(&resolved_trace_id, sql, &[&status_str, &job_id]);
                guard
                    .execute(sql, rusqlite::params![status_str, job_id])
                    .map_err(|err| {
                        db_query_error(
                            format!("공고(id={job_id}) 상태 갱신에 실패했습니다: {err}"),
                            &resolved_trace_id,
                            err,
                        )
                    })?
            }
        };

        if rows_affected == 0 {
            return Err(db_not_found(
                format!("상태를 갱신할 공고(id={job_id})를 찾을 수 없습니다."),
                &resolved_trace_id,
            ));
        }

        Ok(())
    }

    /// 기본 키(`job_id`)로 단건 채용 공고를 조회합니다.
    ///
    /// - 목적: 대상 공고가 존재하면 `Some(JobPosting)`을, 존재하지 않으면 `Ok(None)`을 반환합니다.
    /// - 입력/인자: `conn` - 공유 DB 연결 풀, `job_id` - 조회할 공고 ID, `trace_id` - 분산 추적 식별자
    /// - 반환값: 조회 결과 `Option<JobPosting>`
    /// - 에러: 락 실패(`DB_ERROR_CONNECTION_FAILED`), SQL 실패(`DB_ERROR_QUERY_FAILED`), JSON/상태 역직렬화 실패(`DB_ERROR_DESERIALIZE_FAILED`)
    #[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
    #[tracing::instrument(skip(conn, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
    pub fn get_job_by_id(
        conn: &DbPool,
        job_id: i64,
        trace_id: &str,
    ) -> Result<Option<JobPosting>, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        let sql = format!("SELECT {JOB_SELECT_COLUMNS} FROM job_postings WHERE id = ?1");
        log_sql(&resolved_trace_id, &sql, &[&job_id]);

        let guard = lock_conn(conn, &resolved_trace_id)?;
        let raw_row = guard
            .query_row(&sql, rusqlite::params![job_id], extract_raw_job)
            .optional()
            .map_err(|err| {
                db_query_error(
                    format!("공고(id={job_id}) 단건 조회에 실패했습니다: {err}"),
                    &resolved_trace_id,
                    err,
                )
            })?;

        raw_row
            .map(|row| map_raw_job(row, &resolved_trace_id))
            .transpose()
    }

    /// 기본 키(`job_id`)로 채용 공고를 조회하며, 레코드가 없으면 `DB_WARN_NOT_FOUND`를 반환합니다.
    ///
    /// - 목적: 공고가 반드시 존재해야 하는 상세 조회·지원 세션 실행 경로에서 일관된 미존재 경고를 제공합니다.
    /// - 입력/인자: `conn` - 공유 DB 연결 풀, `job_id` - 조회할 공고 ID, `trace_id` - 분산 추적 식별자
    /// - 반환값: 조회된 `JobPosting`
    /// - 에러: 미존재 시 `DB_WARN_NOT_FOUND`, 기타 DB/역직렬화 오류 시 해당 `AppError`
    #[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
    #[tracing::instrument(skip(conn, trace_id), fields(trace_id = tracing::field::Empty), ret, err)]
    pub fn get_job_by_id_or_not_found(
        conn: &DbPool,
        job_id: i64,
        trace_id: &str,
    ) -> Result<JobPosting, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        Self::get_job_by_id(conn, job_id, &resolved_trace_id)?.ok_or_else(|| {
            db_not_found(
                format!("채용 공고(id={job_id})를 찾을 수 없습니다."),
                &resolved_trace_id,
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::JobProfile;
    use crate::repositories::{open_in_memory_pool, ProfileRepository};
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::EnvFilter;

    /// 테스트용 샘플 `JobPosting` 엔티티를 생성합니다.
    ///
    /// - 목적: 공고 Upsert·필터·정렬·상태 갱신 테스트 픽스처를 간결하게 구성합니다.
    /// - 입력/인자: `platform` - 플랫폼명, `external_id` - 외부 공고 ID, `profile_id` - 프로필 ID, `title` - 제목, `rrf_score` - RRF 점수, `match_score` - 매칭 점수
    /// - 반환값: 신규 생성용 `JobPosting`
    /// - 에러: 없음
    fn sample_job(
        platform: &str,
        external_id: &str,
        profile_id: Option<i64>,
        title: &str,
        rrf_score: f64,
        match_score: i32,
    ) -> JobPosting {
        JobPosting {
            id: None,
            platform: platform.to_string(),
            external_id: external_id.to_string(),
            profile_id,
            company_name: "잡파일럿 주식회사".to_string(),
            title: title.to_string(),
            detail_url: format!("https://example.com/{platform}/{external_id}"),
            deadline: Some("2026-12-31".to_string()),
            applicants_count: 15,
            is_remote: 1,
            location: Some("서울 강남구".to_string()),
            tech_tags: vec!["Rust".to_string(), "Tauri".to_string()],
            rrf_score,
            match_score,
            status: JobStatus::NEW,
            applied_at: None,
            created_at: None,
            updated_at: None,
        }
    }

    /// 테스트용 프로필을 DB에 생성하고 `id`를 반환합니다.
    ///
    /// - 목적: 외래키 `profile_id` 필터링 테스트를 위한 유효한 부모 레코드를 준비합니다.
    /// - 입력/인자: `pool` - 테스트용 인메모리 DB 풀, `name` - 프로필 이름
    /// - 반환값: 생성된 프로필 ID (`i64`)
    /// - 에러: 생성 실패 시 패닉
    fn create_test_profile(pool: &DbPool, name: &str) -> i64 {
        let profile = JobProfile {
            id: None,
            profile_name: name.to_string(),
            portfolio_url: "https://github.com/jobpilot".to_string(),
            tech_tags: vec!["Rust".to_string()],
            search_keywords: vec!["백엔드".to_string()],
            blacklist_keywords: Vec::new(),
            saramin_resume_title: None,
            jobkorea_resume_title: None,
            incruit_resume_title: None,
            career_filter: crate::models::CareerFilter::default(),
            requires_tech_stack: true,
            is_active: true,
            created_at: None,
            updated_at: None,
        };
        ProfileRepository::create_profile(pool, &profile, "test-create-profile")
            .expect("테스트 프로필 생성은 성공해야 합니다")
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

    /// 시나리오 3: `upsert_job_posting` 신규 삽입, 비-`APPLIED` 충돌 갱신, 그리고 `APPLIED` 상태 보존 및 정확한 `id` 반환을 검증합니다.
    ///
    /// - 목적: 동일 `(platform, external_id)` 재수집 시 지원 완료 공고의 상태와 기존 필드가 덮어쓰이지 않음을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_upsert_job_posting_updates_active_and_preserves_applied() {
        let pool = open_in_memory_pool("job-upsert-init").expect("인메모리 풀 생성 실패");
        let profile_id = create_test_profile(&pool, "Rust 백엔드");

        // 1. 신규 공고 삽입
        let initial = sample_job(
            "SARAMIN",
            "sr-1001",
            Some(profile_id),
            "초기 백엔드 공고",
            0.42,
            75,
        );
        let inserted_id =
            JobRepository::upsert_job_posting(&pool, &initial, "trace-upsert-insert")
                .expect("신규 공고 Upsert 삽입은 성공해야 합니다");
        assert!(inserted_id > 0);

        // 2. status != APPLIED 상태일 때 동일 (platform, external_id) 충돌 시 메타데이터 및 점수 갱신
        let mut updated_crawl = initial.clone();
        updated_crawl.company_name = "잡파일럿 주식회사 (갱신)".to_string();
        updated_crawl.title = "갱신된 시니어 Rust 백엔드".to_string();
        updated_crawl.applicants_count = 48;
        updated_crawl.rrf_score = 0.91;
        updated_crawl.match_score = 92;
        updated_crawl.tech_tags = vec!["Rust".to_string(), "SQLite".to_string(), "Axum".to_string()];

        let updated_id =
            JobRepository::upsert_job_posting(&pool, &updated_crawl, "trace-upsert-update")
                .expect("비-APPLIED 공고 Upsert 갱신은 성공해야 합니다");
        assert_eq!(updated_id, inserted_id, "동일 행 ID가 유지되어야 합니다");

        let after_update =
            JobRepository::get_job_by_id_or_not_found(&pool, inserted_id, "trace-read-updated")
                .expect("갱신된 공고 조회 성공");
        assert_eq!(after_update.company_name, "잡파일럿 주식회사 (갱신)");
        assert_eq!(after_update.title, "갱신된 시니어 Rust 백엔드");
        assert_eq!(after_update.applicants_count, 48);
        assert!((after_update.rrf_score - 0.91).abs() < f64::EPSILON);
        assert_eq!(after_update.match_score, 92);
        assert_eq!(after_update.tech_tags, vec!["Rust", "SQLite", "Axum"]);
        assert_eq!(after_update.status, JobStatus::NEW);
        let original_created_at = after_update.created_at.clone();
        assert!(original_created_at.is_some());

        // 3. APPLIED 상태로 전환 후 재수집(status = NEW) 시 APPLIED 상태 및 모든 기존 필드가 보존되는지 검증
        JobRepository::update_job_status(
            &pool,
            inserted_id,
            JobStatus::APPLIED,
            Some("2026-12-02 15:00:00"),
            "trace-mark-applied",
        )
        .expect("APPLIED 상태 변경은 성공해야 합니다");

        let mut recrawled_new = initial.clone();
        recrawled_new.profile_id = None;
        recrawled_new.company_name = "덮어쓰면 안되는 회사명".to_string();
        recrawled_new.title = "덮어쓰면 안되는 제목".to_string();
        recrawled_new.detail_url = "https://example.com/should-not-overwrite".to_string();
        recrawled_new.deadline = Some("2099-01-01".to_string());
        recrawled_new.applicants_count = 999;
        recrawled_new.is_remote = 2;
        recrawled_new.location = Some("부산 해운대구".to_string());
        recrawled_new.tech_tags = vec!["Java".to_string()];
        recrawled_new.rrf_score = 0.11;
        recrawled_new.match_score = 10;
        recrawled_new.status = JobStatus::NEW;

        let preserved_id =
            JobRepository::upsert_job_posting(&pool, &recrawled_new, "trace-upsert-applied")
                .expect("APPLIED 공고 재수집 Upsert도 오류 없이 기존 ID를 반환해야 합니다");
        assert_eq!(
            preserved_id, inserted_id,
            "WHERE job_postings.status != 'APPLIED'로 갱신이 억제되어도 정확한 기존 id가 반환되어야 합니다"
        );

        let preserved =
            JobRepository::get_job_by_id_or_not_found(&pool, inserted_id, "trace-read-preserved")
                .expect("APPLIED 공고 조회 성공");
        assert_eq!(preserved.status, JobStatus::APPLIED);
        assert_eq!(
            preserved.applied_at.as_deref(),
            Some("2026-12-02 15:00:00")
        );
        assert_eq!(preserved.profile_id, Some(profile_id));
        assert_eq!(preserved.company_name, "잡파일럿 주식회사 (갱신)");
        assert_eq!(preserved.title, "갱신된 시니어 Rust 백엔드");
        assert_eq!(preserved.detail_url, "https://example.com/SARAMIN/sr-1001");
        assert_eq!(preserved.deadline.as_deref(), Some("2026-12-31"));
        assert_eq!(preserved.applicants_count, 48);
        assert_eq!(preserved.is_remote, 1);
        assert_eq!(preserved.location.as_deref(), Some("서울 강남구"));
        assert_eq!(preserved.tech_tags, vec!["Rust", "SQLite", "Axum"]);
        assert!((preserved.rrf_score - 0.91).abs() < f64::EPSILON);
        assert_eq!(preserved.match_score, 92);
        assert_eq!(preserved.created_at, original_created_at);
    }

    /// `get_job_postings`의 다중 필터(`profile_id`, `platform`, `status`), 화이트리스트 전체 `order_by` 정렬 및 비정상 `order_by` 거부를 검증합니다.
    ///
    /// - 목적: 조합 필터링, 5종 허용 정렬 키 동작, SQL 인젝션 차단 에러(`DB_ERROR_QUERY_FAILED`)를 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_get_job_postings_filtering_allowlisted_sorting_and_invalid_order_by() {
        let pool = open_in_memory_pool("job-filter-sort-init").expect("인메모리 풀 생성 실패");
        let profile_a = create_test_profile(&pool, "프로필 A");
        let profile_b = create_test_profile(&pool, "프로필 B");

        let mut job1 = sample_job("SARAMIN", "j-1", Some(profile_a), "공고 1", 0.50, 80);
        job1.deadline = Some("2026-12-20".to_string());
        job1.applicants_count = 30;
        let id1 = JobRepository::upsert_job_posting(&pool, &job1, "t1").expect("j-1 삽입");

        let mut job2 = sample_job("JOBKOREA", "j-2", Some(profile_a), "공고 2", 0.95, 70);
        job2.deadline = Some("2026-12-10".to_string());
        job2.applicants_count = 5;
        let id2 = JobRepository::upsert_job_posting(&pool, &job2, "t2").expect("j-2 삽입");

        let mut job3 = sample_job("SARAMIN", "j-3", Some(profile_b), "공고 3", 0.75, 95);
        job3.deadline = Some("2026-12-15".to_string());
        job3.applicants_count = 15;
        job3.status = JobStatus::VIEWED;
        let id3 = JobRepository::upsert_job_posting(&pool, &job3, "t3").expect("j-3 삽입");

        // 필터 조합 검증: profile_id = profile_a
        let by_profile_a =
            JobRepository::get_job_postings(&pool, Some(profile_a), None, None, None, "f-prof")
                .expect("profile_id 필터 조회 실패");
        let ids_a: Vec<Option<i64>> = by_profile_a.iter().map(|j| j.id).collect();
        assert_eq!(ids_a, vec![Some(id2), Some(id1)]); // 기본 rrf_score DESC

        // 필터 조합 검증: platform = SARAMIN + status = VIEWED
        let by_plat_status = JobRepository::get_job_postings(
            &pool,
            None,
            Some("SARAMIN"),
            Some(JobStatus::VIEWED),
            None,
            "f-plat-st",
        )
        .expect("platform+status 필터 조회 실패");
        assert_eq!(by_plat_status.len(), 1);
        assert_eq!(by_plat_status[0].id, Some(id3));

        // 5종 화이트리스트 정렬 키 검증
        let sort_rrf =
            JobRepository::get_job_postings(&pool, None, None, None, Some("rrf_score_desc"), "s1")
                .expect("rrf_score_desc 정렬 실패");
        assert_eq!(
            sort_rrf.iter().map(|j| j.id).collect::<Vec<_>>(),
            vec![Some(id2), Some(id3), Some(id1)]
        );

        let sort_match =
            JobRepository::get_job_postings(&pool, None, None, None, Some("match_score"), "s2")
                .expect("match_score 정렬 실패");
        assert_eq!(
            sort_match.iter().map(|j| j.id).collect::<Vec<_>>(),
            vec![Some(id3), Some(id1), Some(id2)]
        );

        let sort_created = JobRepository::get_job_postings(
            &pool,
            None,
            None,
            None,
            Some("created_at_desc"),
            "s3",
        )
        .expect("created_at_desc 정렬 실패");
        assert_eq!(
            sort_created.iter().map(|j| j.id).collect::<Vec<_>>(),
            vec![Some(id3), Some(id2), Some(id1)]
        );

        let sort_deadline =
            JobRepository::get_job_postings(&pool, None, None, None, Some("deadline_asc"), "s4")
                .expect("deadline_asc 정렬 실패");
        assert_eq!(
            sort_deadline.iter().map(|j| j.id).collect::<Vec<_>>(),
            vec![Some(id2), Some(id3), Some(id1)]
        );

        let sort_applicants = JobRepository::get_job_postings(
            &pool,
            None,
            None,
            None,
            Some("applicants_count"),
            "s5",
        )
        .expect("applicants_count 정렬 실패");
        assert_eq!(
            sort_applicants.iter().map(|j| j.id).collect::<Vec<_>>(),
            vec![Some(id2), Some(id3), Some(id1)]
        );

        // 비허용 order_by (SQL 인젝션 시도 포함) -> DB_ERROR_QUERY_FAILED 반환 검증
        let bad_sort_err = JobRepository::get_job_postings(
            &pool,
            None,
            None,
            None,
            Some("id DESC; DROP TABLE job_postings;--"),
            "trace-bad-order",
        )
        .expect_err("허용되지 않은 order_by는 DB_ERROR_QUERY_FAILED를 반환해야 합니다");
        let bad_resp = bad_sort_err.to_response();
        assert_eq!(bad_resp.code, "DB_ERROR_QUERY_FAILED");
        assert_eq!(bad_resp.trace_id, "trace-bad-order");
    }

    /// `update_job_status`의 명시적/자동 `applied_at` 처리 및 시나리오 5(미존재 `job_id` 조회/갱신 시 `DB_WARN_NOT_FOUND` 반환)를 검증합니다.
    ///
    /// - 목적: 상태 전이 규칙과 미존재 레코드 에러 코드·`trace_id` 보존을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_update_job_status_and_scenario_5_not_found() {
        let pool = open_in_memory_pool("job-status-init").expect("인메모리 풀 생성 실패");
        let job = sample_job("INCRUIT", "inc-77", None, "상태 전이 테스트 공고", 0.65, 85);
        let job_id =
            JobRepository::upsert_job_posting(&pool, &job, "t-insert").expect("공고 삽입 실패");

        // 1. APPLIED + applied_at: None -> COALESCE(applied_at, CURRENT_TIMESTAMP)로 자동 기록
        JobRepository::update_job_status(&pool, job_id, JobStatus::APPLIED, None, "t-auto-apply")
            .expect("APPLIED 자동 타임스탬프 갱신 성공");
        let auto_applied = JobRepository::get_job_by_id_or_not_found(&pool, job_id, "t-read-1")
            .expect("공고 조회 성공");
        assert_eq!(auto_applied.status, JobStatus::APPLIED);
        assert!(
            auto_applied.applied_at.is_some(),
            "APPLIED 전환 시 applied_at이 자동 설정되어야 합니다"
        );

        // 2. APPLIED + explicit applied_at -> 지정된 타임스탬프로 갱신
        JobRepository::update_job_status(
            &pool,
            job_id,
            JobStatus::APPLIED,
            Some("2026-12-01 09:30:00"),
            "t-explicit-apply",
        )
        .expect("명시적 applied_at 갱신 성공");
        let explicit_applied =
            JobRepository::get_job_by_id_or_not_found(&pool, job_id, "t-read-2")
                .expect("공고 조회 성공");
        assert_eq!(
            explicit_applied.applied_at.as_deref(),
            Some("2026-12-01 09:30:00")
        );

        // 3. PASS + applied_at: None -> applied_at NULL 초기화
        JobRepository::update_job_status(&pool, job_id, JobStatus::PASS, None, "t-pass")
            .expect("PASS 전환 성공");
        let passed = JobRepository::get_job_by_id_or_not_found(&pool, job_id, "t-read-3")
            .expect("공고 조회 성공");
        assert_eq!(passed.status, JobStatus::PASS);
        assert!(passed.applied_at.is_none());

        // 4. 시나리오 5: 존재하지 않는 job_id(99999) 조회 및 갱신 검증
        let missing_opt = JobRepository::get_job_by_id(&pool, 99999, "trace-missing-opt")
            .expect("Option 조회 자체는 Ok(None)을 반환해야 합니다");
        assert!(missing_opt.is_none());

        let missing_req_err =
            JobRepository::get_job_by_id_or_not_found(&pool, 99999, "trace-missing-req")
                .expect_err("필수 조회는 미존재 시 DB_WARN_NOT_FOUND를 반환해야 합니다");
        let req_resp = missing_req_err.to_response();
        assert_eq!(req_resp.code, "DB_WARN_NOT_FOUND");
        assert_eq!(req_resp.trace_id, "trace-missing-req");

        let missing_upd_err = JobRepository::update_job_status(
            &pool,
            99999,
            JobStatus::VIEWED,
            None,
            "trace-missing-upd",
        )
        .expect_err("미존재 공고 상태 갱신은 DB_WARN_NOT_FOUND를 반환해야 합니다");
        let upd_resp = missing_upd_err.to_response();
        assert_eq!(upd_resp.code, "DB_WARN_NOT_FOUND");
        assert_eq!(upd_resp.trace_id, "trace-missing-upd");
    }

    /// DB 내 손상된 `tech_tags` JSON 또는 유효하지 않은 `status` 문자열 조회 시 `DB_ERROR_DESERIALIZE_FAILED`가 반환되는지 검증합니다.
    ///
    /// - 목적: 역직렬화 방어 계약을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_job_corrupted_json_or_invalid_status_returns_deserialize_failed() {
        let pool = open_in_memory_pool("job-corrupt-init").expect("인메모리 풀 생성 실패");
        {
            let guard = lock_conn(&pool, "corrupt-insert").expect("락 획득 실패");
            guard
                .execute(
                    "INSERT INTO job_postings (platform, external_id, company_name, title, detail_url, tech_tags, status) VALUES ('SARAMIN', 'bad-json-1', '테스트사', '손상 JSON', 'https://example.com/bad1', '{corrupt-json', 'NEW')",
                    [],
                )
                .expect("손상 JSON 행 삽입 실패");
            guard
                .execute(
                    "INSERT INTO job_postings (platform, external_id, company_name, title, detail_url, tech_tags, status) VALUES ('SARAMIN', 'bad-status-2', '테스트사', '잘못된 상태', 'https://example.com/bad2', '[]', 'UNKNOWN_STATUS')",
                    [],
                )
                .expect("잘못된 status 행 삽입 실패");
        }

        let bad_json_err = JobRepository::get_job_by_id(&pool, 1, "trace-bad-tech-tags")
            .expect_err("손상된 tech_tags JSON은 DB_ERROR_DESERIALIZE_FAILED를 반환해야 합니다");
        let bad_json_resp = bad_json_err.to_response();
        assert_eq!(bad_json_resp.code, "DB_ERROR_DESERIALIZE_FAILED");
        assert_eq!(bad_json_resp.trace_id, "trace-bad-tech-tags");

        let bad_status_err = JobRepository::get_job_by_id(&pool, 2, "trace-bad-status")
            .expect_err("유효하지 않은 status 문자열은 DB_ERROR_DESERIALIZE_FAILED를 반환해야 합니다");
        let bad_status_resp = bad_status_err.to_response();
        assert_eq!(bad_status_resp.code, "DB_ERROR_DESERIALIZE_FAILED");
        assert_eq!(bad_status_resp.trace_id, "trace-bad-status");
    }

    /// `job_postings.tech_tags`가 SQL `NULL`로 저장된 행을 조회할 때 빈 `Vec<String>`으로 무결하게 역직렬화되는지 검증합니다.
    ///
    /// - 목적: `tech_tags` 컬럼의 `NULL` 허용 스키마와 단건/목록 조회 매핑 간 호환성을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_job_null_tech_tags_deserializes_to_empty_vec() {
        let pool = open_in_memory_pool("job-null-tags-init").expect("인메모리 풀 생성 실패");
        {
            let guard = lock_conn(&pool, "null-tags-insert").expect("락 획득 실패");
            guard
                .execute(
                    "INSERT INTO job_postings (platform, external_id, company_name, title, detail_url, tech_tags, status) VALUES ('SARAMIN', 'null-tags-1', '널태그 주식회사', 'NULL 태그 공고', 'https://example.com/null-tags', NULL, 'NEW')",
                    [],
                )
                .expect("tech_tags NULL 테스트 행 삽입 실패");
        }

        let by_id = JobRepository::get_job_by_id(&pool, 1, "trace-null-tags-id")
            .expect("NULL tech_tags 단건 조회는 성공해야 합니다")
            .expect("삽입한 공고가 존재해야 합니다");
        assert!(
            by_id.tech_tags.is_empty(),
            "단건 조회 시 NULL tech_tags는 빈 Vec이어야 합니다: {:?}",
            by_id.tech_tags
        );

        let list = JobRepository::get_job_postings(
            &pool,
            None,
            Some("SARAMIN"),
            None,
            None,
            "trace-null-tags-list",
        )
        .expect("NULL tech_tags 목록 조회는 성공해야 합니다");
        assert_eq!(list.len(), 1);
        assert!(
            list[0].tech_tags.is_empty(),
            "목록 조회 시 NULL tech_tags는 빈 Vec이어야 합니다: {:?}",
            list[0].tech_tags
        );
    }

    /// `get_job_postings`의 비허용 `order_by` 입력(`""`, `" "`, `"RRF_SCORE"`, SQL 인젝션) 차단과 미존재 `profile_id` FK 제약 실패를 검증합니다.
    ///
    /// - 목적: 정렬 키 화이트리스트 경계 입력 방어, 테이블 무결성 보존 및 SQLite 외래키 제약(`DB_ERROR_QUERY_FAILED`) 반환을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_job_invalid_order_by_edge_cases_and_fk_constraint_failure() {
        let pool = open_in_memory_pool("job-edge-fk-init").expect("인메모리 풀 생성 실패");
        let valid_job = sample_job("JOBKOREA", "edge-1", None, "무결성 검증 공고", 0.77, 88);
        let inserted_id = JobRepository::upsert_job_posting(&pool, &valid_job, "trace-edge-ins")
            .expect("유효 공고 삽입은 성공해야 합니다");

        // 1. 빈 문자열, 공백, 대소문자 불일치, SQL 인젝션 문자열 모두 DB_ERROR_QUERY_FAILED로 거부되어야 합니다.
        let invalid_order_cases = [
            ("", "trace-ord-empty"),
            (" ", "trace-ord-space"),
            ("RRF_SCORE", "trace-ord-upper"),
            (
                "rrf_score DESC; DROP TABLE job_postings;--",
                "trace-ord-sqli",
            ),
        ];

        for (bad_order, trace_id) in invalid_order_cases {
            let err = JobRepository::get_job_postings(
                &pool,
                None,
                None,
                None,
                Some(bad_order),
                trace_id,
            )
            .expect_err("허용 목록에 없는 order_by는 실패해야 합니다");
            let resp = err.to_response();
            assert_eq!(resp.code, "DB_ERROR_QUERY_FAILED");
            assert_eq!(resp.trace_id, trace_id);
        }

        // SQL 인젝션 시도 후에도 job_postings 테이블과 기존 행이 온전해야 합니다.
        let intact_list = JobRepository::get_job_postings(&pool, None, None, None, None, "t-intact")
            .expect("인젝션 차단 이후 정상 조회가 가능해야 합니다");
        assert_eq!(intact_list.len(), 1);
        assert_eq!(intact_list[0].id, Some(inserted_id));

        // 2. 존재하지 않는 profile_id로 upsert_job_posting 호출 시 외래키 제약으로 DB_ERROR_QUERY_FAILED 반환
        let fk_invalid_job = sample_job(
            "INCRUIT",
            "fk-invalid-1",
            Some(99999),
            "미존재 프로필 FK 공고",
            0.55,
            60,
        );
        let fk_err = JobRepository::upsert_job_posting(&pool, &fk_invalid_job, "trace-fk-fail")
            .expect_err("미존재 profile_id Upsert는 FK 제약으로 실패해야 합니다");
        let fk_resp = fk_err.to_response();
        assert_eq!(fk_resp.code, "DB_ERROR_QUERY_FAILED");
        assert_eq!(fk_resp.trace_id, "trace-fk-fail");
    }

    /// 모든 `JobRepository` 쿼리 실행 직전 `target: "db::query"` `DEBUG` 로그에 `trace_id`, SQL 전문, 비마스킹 파라미터가 기록되는지 검증합니다.
    ///
    /// - 목적: `upsert_job_posting` 후속 ID 조회를 포함한 모든 SQL 실행 경로에서 `TraceIdLayer` 호환성 및 비마스킹 SQL 로깅과 `return=` 종료 로그의 `trace_id` 기록을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 로그 캡처 또는 포맷 단언 실패 시 패닉
    #[test]
    fn test_job_repository_emits_unmasked_db_query_debug_logs() {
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

        let pool = open_in_memory_pool("job-log-init").expect("인메모리 풀 생성 실패");

        tracing::subscriber::with_default(subscriber, || {
            tracing::callsite::rebuild_interest_cache();
            let job = sample_job("SARAMIN", "log-ext-1", None, "로그 검증 Rust 공고", 0.88, 90);
            let job_id = JobRepository::upsert_job_posting(&pool, &job, "trace-job-sql-01")
                .expect("명시적 trace_id Upsert 실패");

            // 빈 trace_id 전달 시에도 TraceIdLayer 패닉 없이 UUID v4가 자동 생성되어 기록되어야 합니다.
            let list = JobRepository::get_job_postings(
                &pool,
                None,
                Some("SARAMIN"),
                Some(JobStatus::NEW),
                Some("rrf_score"),
                "",
            )
            .expect("빈 trace_id 목록 조회 실패");
            assert_eq!(list.len(), 1);
            assert_eq!(list[0].id, Some(job_id));
        });

        let output = String::from_utf8(
            buffer
                .lock()
                .expect("테스트 로그 버퍼 잠금 실패")
                .clone(),
        )
        .expect("로그 출력은 유효한 UTF-8이어야 합니다");

        assert!(
            output.contains("[DEBUG] [db::query] [trace-job-sql-01] Executing SQL"),
            "명시적 trace_id의 db::query DEBUG 로그가 누락되었습니다:\n{output}"
        );
        assert!(
            output.contains("INSERT INTO job_postings"),
            "Upsert SQL 전문이 로그에 포함되어야 합니다:\n{output}"
        );
        assert!(
            output.contains("SELECT id FROM job_postings WHERE platform = ?1 AND external_id = ?2"),
            "Upsert 후속 ID 조회 SQL 전문이 로그에 포함되어야 합니다:\n{output}"
        );
        assert!(
            output.contains("로그 검증 Rust 공고") && output.contains("log-ext-1"),
            "마스킹 없는 바인딩 파라미터가 로그에 포함되어야 합니다:\n{output}"
        );

        let select_log_line = output
            .lines()
            .find(|line| {
                line.contains("[DEBUG] [db::query]") && line.contains("AND platform = ?1")
            })
            .expect("get_job_postings db::query DEBUG 로그 라인을 찾을 수 없습니다");
        assert!(
            !select_log_line.contains("[-]")
                && !select_log_line.contains("[None]")
                && !select_log_line.contains("[Empty]"),
            "빈 trace_id 호출에서도 유효한 UUID v4가 기록되어야 합니다: {select_log_line}"
        );
        assert!(
            select_log_line.contains("SARAMIN") && select_log_line.contains("NEW"),
            "동적 필터 파라미터가 마스킹 없이 출력되어야 합니다: {select_log_line}"
        );

        // #[tracing::instrument(..., ret, err)]의 INFO return= 종료 로그도 명시적/자동 생성 trace_id를 유지해야 합니다.
        let explicit_return_line = output
            .lines()
            .find(|line| {
                line.contains("[INFO]")
                    && line.contains("[trace-job-sql-01]")
                    && line.contains("return=")
            })
            .expect("명시적 trace_id의 instrument return= INFO 로그를 찾을 수 없습니다");
        assert!(
            !explicit_return_line.contains("[-]")
                && !explicit_return_line.contains("[None]")
                && !explicit_return_line.contains("[Empty]"),
            "명시적 trace_id return= 로그에 무효 자리표시자가 없어야 합니다: {explicit_return_line}"
        );

        let auto_return_line = output
            .lines()
            .find(|line| line.contains("[INFO]") && line.contains("return=[JobPosting"))
            .expect("빈 trace_id get_job_postings의 instrument return= INFO 로그를 찾을 수 없습니다");
        assert!(
            !auto_return_line.contains("[-]")
                && !auto_return_line.contains("[None]")
                && !auto_return_line.contains("[Empty]"),
            "빈 trace_id return= 로그에도 유효한 UUID v4가 기록되어야 합니다: {auto_return_line}"
        );
        let auto_trace_pattern = regex::Regex::new(
            r"^\[\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}\.\d{3}\] \[INFO\] \[[^\]]+\] \[([^\]]+)\] return=\[JobPosting",
        )
        .expect("return= 로그 정규식 컴파일에 실패했습니다");
        let caps = auto_trace_pattern
            .captures(auto_return_line)
            .unwrap_or_else(|| {
                panic!("return= 로그 포맷에서 trace_id를 추출할 수 없습니다: {auto_return_line}")
            });
        let auto_trace_id = caps.get(1).expect("trace_id 캡처 그룹").as_str();
        let parsed_uuid = uuid::Uuid::parse_str(auto_trace_id)
            .expect("return= 로그에 기록된 자동 trace_id는 유효한 UUID여야 합니다");
        assert_eq!(parsed_uuid.get_version(), Some(uuid::Version::Random));
    }

    /// `upsert_job_posting`의 비-`APPLIED` 공고 `detail_url` 갱신 및 `upsert_job_postings_batch`의 삽입·갱신·`APPLIED` 보존·트랜잭션 롤백을 검증합니다.
    ///
    /// - 목적: 단건/일괄 Upsert에서 `detail_url`이 정상 갱신되고, `BatchUpsertOutcome`의 `inserted_count`·`updated_count`·`preserved_applied_count`·`persisted_ids`가 정확히 집계되며, 오류 시 트랜잭션이 원자적으로 롤백됨을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_upsert_job_postings_batch_and_detail_url_refresh() {
        let pool = open_in_memory_pool("job-batch-upsert-init").expect("인메모리 풀 생성 실패");
        let profile_id = create_test_profile(&pool, "일괄 Upsert 프로필");

        // 0. 빈 슬라이스 전달 시 DB 접근 없이 0건 결과 반환
        let empty_outcome = JobRepository::upsert_job_postings_batch(&pool, &[], "trace-batch-empty")
            .expect("빈 슬라이스 일괄 Upsert는 성공해야 합니다");
        assert_eq!(
            empty_outcome,
            BatchUpsertOutcome {
                inserted_count: 0,
                updated_count: 0,
                preserved_applied_count: 0,
                persisted_ids: Vec::new(),
            }
        );

        // 1. 단건 Upsert에서 비-APPLIED 공고의 detail_url 갱신 검증
        let first = sample_job("SARAMIN", "batch-1", Some(profile_id), "기존 공고 1", 0.5, 70);
        let id1 = JobRepository::upsert_job_posting(&pool, &first, "t-first").expect("공고 1 삽입");
        let mut first_refreshed = first.clone();
        first_refreshed.detail_url = "https://example.com/SARAMIN/batch-1?refreshed=1".to_string();
        JobRepository::upsert_job_posting(&pool, &first_refreshed, "t-first-refresh")
            .expect("비-APPLIED 공고 detail_url 갱신");
        let after_refresh =
            JobRepository::get_job_by_id_or_not_found(&pool, id1, "t-read-refresh")
                .expect("갱신된 공고 조회");
        assert_eq!(
            after_refresh.detail_url,
            "https://example.com/SARAMIN/batch-1?refreshed=1"
        );

        // 2. APPLIED 상태 공고와 NEW 상태 공고 선행 준비
        let applied_seed = sample_job("JOBKOREA", "batch-2", Some(profile_id), "지원 완료 공고", 0.6, 80);
        let id2 = JobRepository::upsert_job_posting(&pool, &applied_seed, "t-second")
            .expect("공고 2 삽입");
        JobRepository::update_job_status(
            &pool,
            id2,
            JobStatus::APPLIED,
            Some("2026-12-03 10:00:00"),
            "t-second-applied",
        )
        .expect("공고 2 APPLIED 상태 전환");

        // 3. 일괄 Upsert: id1(갱신 1) + id2(APPLIED 보존 1) + batch-3(신규 삽입 1)
        let mut update_item = first_refreshed.clone();
        update_item.title = "일괄 갱신된 공고 1".to_string();
        update_item.detail_url = "https://example.com/SARAMIN/batch-1?v2=1".to_string();
        update_item.match_score = 95;

        let mut preserved_item = applied_seed.clone();
        preserved_item.title = "덮어쓰면 안되는 제목".to_string();
        preserved_item.detail_url = "https://example.com/should-not-change".to_string();
        preserved_item.status = JobStatus::NEW;

        let new_item = sample_job("INCRUIT", "batch-3", Some(profile_id), "신규 공고 3", 0.9, 98);

        let batch_outcome = JobRepository::upsert_job_postings_batch(
            &pool,
            &[update_item, preserved_item, new_item],
            "trace-batch-mix",
        )
        .expect("일괄 Upsert 실행은 성공해야 합니다");

        assert_eq!(batch_outcome.inserted_count, 1);
        assert_eq!(batch_outcome.updated_count, 1);
        assert_eq!(batch_outcome.preserved_applied_count, 1);
        assert_eq!(batch_outcome.persisted_ids.len(), 3);
        assert_eq!(batch_outcome.persisted_ids[0], id1);
        assert_eq!(batch_outcome.persisted_ids[1], id2);
        let id3 = batch_outcome.persisted_ids[2];
        assert!(id3 > id2);

        let check_updated =
            JobRepository::get_job_by_id_or_not_found(&pool, id1, "t-chk-1").expect("id1 조회");
        assert_eq!(check_updated.title, "일괄 갱신된 공고 1");
        assert_eq!(
            check_updated.detail_url,
            "https://example.com/SARAMIN/batch-1?v2=1"
        );
        assert_eq!(check_updated.match_score, 95);

        let check_preserved =
            JobRepository::get_job_by_id_or_not_found(&pool, id2, "t-chk-2").expect("id2 조회");
        assert_eq!(check_preserved.status, JobStatus::APPLIED);
        assert_eq!(check_preserved.title, "지원 완료 공고");
        assert_eq!(
            check_preserved.applied_at.as_deref(),
            Some("2026-12-03 10:00:00")
        );

        // 4. 트랜잭션 원자성 검증: 두 번째 공고의 FK 제약 오류 시 첫 번째 신규 공고도 롤백되어야 합니다.
        let rollback_ok = sample_job("SARAMIN", "rollback-1", Some(profile_id), "롤백 대상", 0.3, 50);
        let rollback_bad = sample_job("SARAMIN", "rollback-2", Some(99999), "FK 실패 대상", 0.2, 40);
        let rollback_err = JobRepository::upsert_job_postings_batch(
            &pool,
            &[rollback_ok, rollback_bad],
            "trace-batch-rollback",
        )
        .expect_err("잘못된 FK가 포함된 배치는 실패하고 롤백되어야 합니다");
        assert_eq!(rollback_err.to_response().code, "DB_ERROR_QUERY_FAILED");

        let all_jobs =
            JobRepository::get_job_postings(&pool, None, None, None, None, "t-after-rollback")
                .expect("롤백 후 목록 조회");
        assert_eq!(
            all_jobs.len(),
            3,
            "롤백 이후에도 기존 3건만 유지되어야 합니다"
        );
        assert!(
            !all_jobs.iter().any(|j| j.external_id == "rollback-1"),
            "트랜잭션 롤백으로 첫 번째 배치 아이템도 저장되지 않아야 합니다"
        );
    }

    #[test]
    fn test_cleanup_expired_and_clear_new_jobs_preserves_applied() {
        let pool = open_in_memory_pool("job-cleanup-init").expect("인메모리 풀 생성 실패");
        let p1 = create_test_profile(&pool, "프로필1");
        let p2 = create_test_profile(&pool, "프로필2");

        let mut expired_new = sample_job("SARAMIN", "exp-1", Some(p1), "마감된 미지원", 0.5, 50);
        expired_new.deadline = Some("2020-01-01".to_string());
        let mut expired_applied = sample_job("SARAMIN", "exp-applied", Some(p1), "마감된 지원완료", 0.6, 60);
        expired_applied.deadline = Some("2020-01-01".to_string());
        expired_applied.status = JobStatus::APPLIED;

        let mut stale_open = sample_job("JOBKOREA", "stale-1", Some(p1), "오래된 상시", 0.4, 40);
        stale_open.deadline = None;

        let mut active_new = sample_job("SARAMIN", "active-new", Some(p1), "진행중 NEW", 0.7, 70);
        active_new.deadline = Some("2099-12-31".to_string());

        let mut active_viewed = sample_job("SARAMIN", "active-viewed", Some(p1), "열람중", 0.8, 80);
        active_viewed.deadline = Some("2099-12-31".to_string());
        active_viewed.status = JobStatus::VIEWED;

        let mut active_pass = sample_job("SARAMIN", "active-pass", Some(p1), "보류 PASS", 0.3, 30);
        active_pass.deadline = Some("2099-12-31".to_string());
        active_pass.status = JobStatus::PASS;

        let other_profile_new = sample_job("JOBKOREA", "p2-new", Some(p2), "다른 프로필 NEW", 0.9, 90);

        JobRepository::upsert_job_postings_batch(
            &pool,
            &[
                expired_new,
                expired_applied,
                stale_open,
                active_new,
                active_viewed,
                active_pass,
                other_profile_new,
            ],
            "t-seed-cleanup",
        )
        .expect("시드 삽입 성공");

        // stale-1의 created_at을 20일 전으로 강제 설정
        {
            let guard = lock_conn(&pool, "t-age").expect("락 획득");
            guard
                .execute(
                    "UPDATE job_postings SET created_at = datetime('now', '-20 days') WHERE external_id = 'stale-1'",
                    [],
                )
                .expect("created_at 갱신");
            let deleted = JobRepository::cleanup_expired_job_postings_conn(&guard, "2026-12-06", "t-cleanup")
                .expect("만료 정리 실행");
            assert_eq!(deleted, 2, "마감 1건 + 14일 TTL 만료 1건만 삭제되어야 합니다");
        }

        // p1의 NEW/VIEWED 미지원 공고만 비우기
        let cleared = JobRepository::clear_new_jobs_for_profile(&pool, p1, "t-clear-new")
            .expect("미지원 일괄 삭제 성공");
        assert_eq!(cleared, 2, "p1의 진행중 NEW + VIEWED 2건이 삭제되어야 합니다");

        let remaining = JobRepository::get_job_postings(&pool, None, None, None, None, "t-remaining")
            .expect("잔여 조회");
        let remaining_ids: Vec<&str> = remaining.iter().map(|j| j.external_id.as_str()).collect();
        assert!(remaining_ids.contains(&"exp-applied"), "APPLIED는 영구 보존되어야 합니다");
        assert!(remaining_ids.contains(&"active-pass"), "PASS는 보존되어야 합니다");
        assert!(remaining_ids.contains(&"p2-new"), "다른 프로필의 공고는 보존되어야 합니다");
        assert!(!remaining_ids.contains(&"exp-1"));
        assert!(!remaining_ids.contains(&"stale-1"));
        assert!(!remaining_ids.contains(&"active-new"));
        assert!(!remaining_ids.contains(&"active-viewed"), "VIEWED도 초기화 후 새로고침 대상이므로 삭제되어야 합니다");
    }
}
