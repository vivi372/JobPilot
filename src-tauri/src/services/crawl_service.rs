//! 프로필 기반 병렬 목록 수집, 1차 필터링, RRF 앙상블 랭킹, 선별 상세 보강 및 DB Upsert 오케스트레이션 서비스 모듈.

use std::collections::{HashMap, HashSet, VecDeque};

use crate::crawlers::{CrawlManager, RawJobItem};
use crate::models::{
    AppSettings, CrawlAndRankSummary, JobPosting, JobProfile, JobStatus, QueryCrawlResult,
};
use crate::repositories::{DbPool, JobRepository, ProfileRepository, SettingsRepository};
use crate::services::filter_service::FilterService;
use crate::services::ranking_service::{RankingService, DEFAULT_DETAIL_SCRAPE_LIMIT};
use crate::utils::error_util::{build_error_code, AppDomain, AppError, AppErrorResponse, UxTag};
use crate::utils::trace_util;

/// 모든 필드가 0으로 초기화된 `CrawlAndRankSummary` 기본값을 생성합니다.
///
/// - 목적: 키워드 부재, 수집 0건, 전원 필터 탈락 등 조기 종료 분기에서 일관된 0건 요약 DTO를 반환합니다.
/// - 입력/인자: 없음
/// - 반환값: 모든 수치 필드가 `0`인 `CrawlAndRankSummary`
/// - 에러: 없음
fn empty_crawl_and_rank_summary() -> CrawlAndRankSummary {
    CrawlAndRankSummary {
        total_fetched: 0,
        filtered_count: 0,
        ranked_count: 0,
        detail_scraped: 0,
        inserted_count: 0,
        updated_count: 0,
    }
}

/// 검색 키워드 슬라이스에서 앞뒤 공백을 제거하고 빈 항목·중복 키워드를 입력 순서를 유지하며 걸러냅니다.
///
/// - 목적: 동일 키워드 중복 크롤링과 빈 검색어 호출을 사전에 방지하면서 프로필에 등록된 키워드 우선순위를 보존합니다.
/// - 입력/인자: `keywords` - 프로필에 설정된 원본 검색 키워드 슬라이스
/// - 반환값: 정제 및 중복 제거된 유효 키워드 `Vec<String>`
/// - 에러: 없음
fn deduplicate_trimmed_keywords(keywords: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut unique = Vec::new();
    for raw in keywords {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let owned = trimmed.to_string();
        if seen.insert(owned.clone()) {
            unique.push(owned);
        }
    }
    unique
}

/// 단일 키워드에 대해 여러 플랫폼에서 수집된 원시 공고 목록을 플랫폼별 내부 순서를 유지한 채 라운드로빈으로 교차 배치합니다.
///
/// - 목적: `CrawlManager::crawl_all_platforms`가 플랫폼 단위로 순차 병합해 반환한 목록을 라운드로빈 교차 배치하여,
///   잡코리아·인크루트 1위 공고가 사람인 20위권 뒤로 밀려 RRF 순위에서 불이익을 받지 않도록 공정한 쿼리 내 순위를 부여합니다.
/// - 입력/인자: `items` - 단일 검색어에 대해 플랫폼별로 수집된 원시 공고 벡터
/// - 반환값: 각 플랫폼의 상대 순서를 보존하며 라운드로빈 교차 병합된 `Vec<RawJobItem>`
/// - 에러: 없음
fn interleave_by_platform(items: Vec<RawJobItem>) -> Vec<RawJobItem> {
    let mut platform_order: Vec<String> = Vec::new();
    let mut queues: HashMap<String, VecDeque<RawJobItem>> = HashMap::new();

    for item in items {
        let queue = queues.entry(item.platform.clone()).or_insert_with(|| {
            platform_order.push(item.platform.clone());
            VecDeque::new()
        });
        queue.push_back(item);
    }

    let total_len: usize = queues.values().map(VecDeque::len).sum();
    let mut interleaved = Vec::with_capacity(total_len);

    // 각 플랫폼 큐의 맨 앞 원소를 순차적으로 1개씩 꺼내어 플랫폼 간 공정한 1-based 순위 분포를 만듭니다.
    loop {
        let mut pulled_any = false;
        for platform in &platform_order {
            if let Some(queue) = queues.get_mut(platform) {
                if let Some(item) = queue.pop_front() {
                    interleaved.push(item);
                    pulled_any = true;
                }
            }
        }
        if !pulled_any {
            break;
        }
    }

    interleaved
}

/// 직무 프로필 조회부터 3사 병렬 목록 크롤링, 1차 필터링, RRF 랭킹, 선별 상세 크롤링, DB Upsert까지 조율하는 오케스트레이션 서비스.
///
/// - 목적: 직접 SQL을 실행하지 않고 리포지토리(`ProfileRepository`, `SettingsRepository`, `JobRepository`)와 하위 서비스(`CrawlManager`, `FilterService`, `RankingService`)만을 조합해 공고 수집·랭킹 파이프라인을 완결합니다.
/// - 입력/인자: 해당 없음(생성자를 통해 의존성을 주입받아 초기화)
/// - 반환값: 해당 없음(서비스 구조체)
/// - 에러: 해당 없음
#[derive(Debug, Clone)]
pub struct CrawlService {
    /// SQLite 연결 풀(`ProfileRepository`, `SettingsRepository`, `JobRepository` 경유 전용).
    db_pool: DbPool,
    /// 3사 병렬 목록 수집 및 상세 Lazy 크롤링 매니저.
    crawl_manager: CrawlManager,
    /// 1차 하드 룰(블랙리스트·경력 초과·빈 항목 제거) 필터 서비스.
    filter_service: FilterService,
    /// 다중 쿼리 RRF(k=60) 앙상블 랭킹 및 `match_score`(0~100) 산출 서비스.
    ranking_service: RankingService,
    /// 상세 페이지 Lazy 크롤링을 수행할 상위 공고 수 제한(20..=30 범위).
    detail_scrape_limit: usize,
}

impl CrawlService {
    /// 기본 운영 설정의 `CrawlManager`를 생성하여 `CrawlService`를 초기화합니다.
    ///
    /// - 목적: Tauri 애플리케이션 부팅 시(`main.rs`) 네트워크 호출 없이 서비스 인스턴스를 생성해 상태에 등록합니다.
    /// - 입력/인자: `db_pool` - 초기화된 SQLite 공유 연결 풀
    /// - 반환값: 초기화된 `CrawlService` 인스턴스
    /// - 에러: `CrawlManager` HTTP 클라이언트 초기화 실패 시 `CRAWL_ERROR_NETWORK`
    #[allow(clippy::result_large_err)] // 공용 AppError 시그니처 유지를 위한 결과 에러 크기 예외 허용
    pub fn new(db_pool: DbPool) -> Result<Self, AppError> {
        let crawl_manager = CrawlManager::new()?;
        Ok(Self::with_crawl_manager(db_pool, crawl_manager))
    }

    /// 사용자 지정 `CrawlManager`를 주입하여 `CrawlService`를 생성합니다.
    ///
    /// - 목적: 오프라인 테스트에서 로컬 목 HTTP 서버가 연결된 `CrawlManager`를 주입해 종단간 파이프라인을 검증할 수 있도록 합니다.
    /// - 입력/인자: `db_pool` - 공유 SQLite 연결 풀, `crawl_manager` - 외부에서 구성된 `CrawlManager`
    /// - 반환값: `DEFAULT_DETAIL_SCRAPE_LIMIT`(25건)이 적용된 `CrawlService`
    /// - 에러: 없음
    #[allow(dead_code)] // Task 08 IPC 연결 전 바이너리 크레이트(main.rs) 미호출 경로 경고 허용
    pub fn with_crawl_manager(db_pool: DbPool, crawl_manager: CrawlManager) -> Self {
        Self {
            db_pool,
            crawl_manager,
            filter_service: FilterService::new(),
            ranking_service: RankingService::new(),
            detail_scrape_limit: DEFAULT_DETAIL_SCRAPE_LIMIT,
        }
    }

    /// 상세 페이지 Lazy 크롤링 대상 상위 공고 건수 상한을 `20..=30` 범위 내로 설정합니다.
    ///
    /// - 목적: 상위 20~30개 공고만 상세 수집하는 아키텍처 불변식을 유지하면서 테스트·운영 튜닝을 지원합니다.
    /// - 입력/인자: `self` - 소유권 이전 `CrawlService`, `limit` - 희망 상세 크롤링 건수(`20..=30`으로 클램핑)
    /// - 반환값: 상한이 갱신된 `CrawlService`
    /// - 에러: 없음
    #[allow(dead_code)] // Task 08 IPC 연결 전 바이너리 크레이트(main.rs) 미호출 경로 경고 허용
    pub fn with_detail_scrape_limit(mut self, limit: usize) -> Self {
        self.detail_scrape_limit = limit.clamp(20, 30);
        self
    }

    /// 지정된 직무 프로필(`profile_id`) 기준으로 3사 병렬 수집부터 필터링·RRF 랭킹·상세 보강·SQLite Upsert까지 일괄 실행합니다.
    ///
    /// - 목적: 프로필 키워드별 병렬 크롤링 결과를 라운드로빈 교차 배치한 뒤 1차 필터링, `k=60` RRF 랭킹, 상위 공고 Lazy 상세 크롤링, `match_score` 계산, `APPLIED` 보존 일괄 Upsert를 수행합니다.
    /// - 입력/인자:
    ///   - `&self` - `CrawlService` 참조
    ///   - `profile_id` - 실행 대상 `job_profiles.id`
    ///   - `trace_id` - 분산 추적 식별자(공백 시 UUID v4 자동 발급)
    /// - 반환값: 수집·필터·랭킹·상세·삽입·갱신 건수가 담긴 `CrawlAndRankSummary`
    /// - 에러:
    ///   - 프로필 미존재 시 `PROFILE_FIELD_NOT_FOUND`
    ///   - DB 조회·Upsert 실패 시 `DB_*`
    ///   - 모든 키워드 크롤링이 전부 실패한 경우 마지막 `CRAWL_*` 에러 전파
    ///   - 랭킹/점수 계산 수치 오류 시 `RANK_ERROR_CALCULATION`
    #[allow(dead_code)] // Task 08 Tauri IPC 커맨드 연결 전 바이너리 크레이트(main.rs) 미호출 경로 허용
    #[allow(clippy::result_large_err)]
    #[tracing::instrument(skip(self), ret, err)]
    pub async fn execute_crawl_and_rank(
        &self,
        profile_id: i64,
        trace_id: &str,
    ) -> Result<CrawlAndRankSummary, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        // 1단계: ProfileRepository로 직무 프로필을 조회하며 미존재 시 PROFILE_FIELD_NOT_FOUND 반환
        let profile = ProfileRepository::get_profile_by_id(
            &self.db_pool,
            profile_id,
            &resolved_trace_id,
        )?
        .ok_or_else(|| {
            AppError::Structured(AppErrorResponse::new(
                AppDomain::Profile,
                UxTag::Field,
                "NOT_FOUND",
                format!("요청한 직무 프로필(id={profile_id})을 찾을 수 없습니다."),
                &resolved_trace_id,
            ))
        })?;

        // 2단계: SettingsRepository로 전역 블랙리스트 설정 조회
        let settings = SettingsRepository::get_settings(&self.db_pool, &resolved_trace_id)?;

        // 3단계: 검색 키워드 트리밍 및 중복 제거 (모두 비어 있으면 RANK_WARN_EMPTY_INPUT 경고 후 0건 반환)
        let unique_keywords = deduplicate_trimmed_keywords(&profile.search_keywords);
        if unique_keywords.is_empty() {
            let warn_code = build_error_code(AppDomain::Rank, UxTag::Warn, "EMPTY_INPUT");
            tracing::warn!(
                code = %warn_code,
                trace_id = %resolved_trace_id,
                profile_id = profile_id,
                "직무 프로필에 유효한 검색 키워드가 없어 크롤링 및 랭킹을 건너뜁니다."
            );
            return Ok(empty_crawl_and_rank_summary());
        }

        // 4단계: 선호 근무 지역을 3사 지역 코드로 변환한 뒤 고유 키워드별로 병렬 크롤링 실행
        let location_codes =
            crate::helpers::location_helper::resolve_locations(&settings.preferred_locations);
        let crawl_tasks = unique_keywords.iter().map(|kw| {
            let keyword = kw.clone();
            let task_trace_id = resolved_trace_id.clone();
            let task_locations = &location_codes;
            let task_career = &profile.career_filter;
            async move {
                let result = self
                    .crawl_manager
                    .crawl_all_platforms_with_filters(
                        std::slice::from_ref(&keyword),
                        task_locations,
                        task_career,
                        &task_trace_id,
                    )
                    .await;
                (keyword, result)
            }
        });
        let crawl_outcomes = futures_util::future::join_all(crawl_tasks).await;

        let mut query_results = Vec::with_capacity(unique_keywords.len());
        let mut success_count = 0usize;
        let mut last_err: Option<AppError> = None;

        for (kw, result) in crawl_outcomes {
            match result {
                Ok(items) => {
                    success_count += 1;
                    // 플랫폼 간 1-based 순위 공정성을 위해 라운드로빈 교차 배치 후 쿼리 결과로 적재합니다.
                    let interleaved = interleave_by_platform(items);
                    query_results.push(QueryCrawlResult {
                        query: kw,
                        items: interleaved,
                    });
                }
                Err(err) => {
                    tracing::error!(
                        trace_id = %resolved_trace_id,
                        keyword = %kw,
                        code = %err.to_response().code,
                        error = %err,
                        "검색 키워드별 3사 목록 크롤링 실패 (결함 격리)"
                    );
                    last_err = Some(err);
                }
            }
        }

        // 모든 키워드 크롤링이 전부 실패한 경우 마지막 크롤링 에러를 호출자에게 전파합니다.
        if success_count == 0 {
            if let Some(err) = last_err {
                return Err(err);
            }
        }

        // 5단계: 필터링 -> RRF 랭킹 -> 선별 상세 -> match_score -> JobRepository 일괄 Upsert 위임
        self.execute_rank_and_persist_from_queries(
            &profile,
            &settings,
            &query_results,
            &resolved_trace_id,
        )
        .await
    }

    /// 사전 수집된 쿼리별 원시 공고 묶음(`query_results`)에 대해 필터링·RRF 랭킹·선별 상세·점수 산출·DB Upsert를 실행합니다.
    ///
    /// - 목적: `execute_crawl_and_rank`의 핵심 후속 파이프라인을 단일 경로로 제공하여 운영 크롤링과 결정적 통합 테스트가 동일한 로직을 검증하도록 합니다.
    /// - 입력/인자:
    ///   - `&self` - `CrawlService` 참조
    ///   - `profile` - 대상 직무 프로필(`id`, `tech_tags` 사용)
    ///   - `settings` - 전역 설정(`blacklist_keywords` 사용)
    ///   - `query_results` - 쿼리별 원시 공고 목록 슬라이스
    ///   - `trace_id` - 분산 추적 식별자
    /// - 반환값: 파이프라인 실행 요약 `CrawlAndRankSummary`
    /// - 에러: 랭킹/점수 수치 이상(`RANK_ERROR_CALCULATION`) 또는 DB Upsert 오류(`DB_*`)
    #[allow(dead_code)] // Task 08 Tauri IPC 커맨드 연결 전 바이너리 크레이트(main.rs) 미호출 경로 허용
    #[allow(clippy::result_large_err)]
    #[tracing::instrument(skip(self), ret, err)]
    pub async fn execute_rank_and_persist_from_queries(
        &self,
        profile: &JobProfile,
        settings: &AppSettings,
        query_results: &[QueryCrawlResult],
        trace_id: &str,
    ) -> Result<CrawlAndRankSummary, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        // 1단계: 1차 하드 룰 필터링 (블랙리스트, 5년 이상 경력/시니어 정규식, 빈 필드 및 item_empty 배제)
        let (filtered_queries, total_fetched, filtered_count) =
            self.filter_service.filter_query_results(
                query_results,
                &settings.blacklist_keywords,
                &resolved_trace_id,
            )?;

        // 수집된 원시 공고가 0건이면 RANK_WARN_EMPTY_INPUT 경고를 남기고 조기 종료합니다.
        if total_fetched == 0 {
            let warn_code = build_error_code(AppDomain::Rank, UxTag::Warn, "EMPTY_INPUT");
            tracing::warn!(
                code = %warn_code,
                trace_id = %resolved_trace_id,
                "수집된 원시 공고가 0건이어서 RRF 랭킹 및 저장을 건너뜁니다."
            );
            return Ok(empty_crawl_and_rank_summary());
        }

        // 전원 필터 탈락 시에는 이미 FilterService에서 FILTER_WARN_ALL_DROPPED만 기록되었으므로
        // rank_candidates를 호출해 불필요한 RANK_WARN_EMPTY_INPUT이 중복 기록되지 않도록 즉시 반환합니다.
        if filtered_count == total_fetched {
            return Ok(CrawlAndRankSummary {
                total_fetched,
                filtered_count,
                ranked_count: 0,
                detail_scraped: 0,
                inserted_count: 0,
                updated_count: 0,
            });
        }

        // 2단계: 다중 검색어 k=60 1-based RRF 앙상블 랭킹 및 중복 단일화
        let candidates = self
            .ranking_service
            .rank_candidates(&filtered_queries, &resolved_trace_id)?;

        // 3단계: 랭킹된 후보를 JobPosting 엔티티로 변환 (상세 보강 및 match_score 산출 전 초기 상태)
        let mut job_postings: Vec<JobPosting> = candidates
            .into_iter()
            .map(|candidate| JobPosting {
                id: None,
                platform: candidate.item.platform,
                external_id: candidate.item.external_id,
                profile_id: profile.id,
                company_name: candidate.item.company_name,
                title: candidate.item.title,
                detail_url: candidate.item.detail_url,
                deadline: candidate.item.deadline,
                applicants_count: candidate.item.applicants_count,
                is_remote: 0,
                location: candidate.item.location,
                tech_tags: Vec::new(),
                rrf_score: candidate.rrf_score,
                match_score: 0,
                status: JobStatus::NEW,
                applied_at: None,
                created_at: None,
                updated_at: None,
            })
            .collect();

        // 4단계: RRF 상위 detail_scrape_limit(20~30, 기본 25)건에 한해 Lazy 상세 페이지 크롤링 수행
        let detail_scraped = job_postings.len().min(self.detail_scrape_limit);
        self.crawl_manager
            .fetch_details_lazy(&mut job_postings[..detail_scraped], &resolved_trace_id)
            .await?;

        // 5단계: RRF 정규화(70) + 근무형태(15) + 기술 스택 일치(15) 기반 match_score(0~100) 계산
        // requires_tech_stack == true인 경우 전역 보유 역량(global_skills)을 우선 사용하고, 비개발 직무(false)는 빈 슬라이스를 전달합니다.
        let effective_tech_tags: Vec<String> = if profile.requires_tech_stack {
            if !settings.global_skills.is_empty() {
                settings.global_skills.clone()
            } else {
                profile.tech_tags.clone()
            }
        } else {
            Vec::new()
        };
        self.ranking_service.calculate_match_scores(
            &mut job_postings,
            &effective_tech_tags,
            &resolved_trace_id,
        )?;

        // 6단계: 만료 공고 자동 정리 후 JobRepository를 통해 단일 트랜잭션 일괄 Upsert (APPLIED 상태 및 applied_at 보존)
        JobRepository::cleanup_expired_job_postings(&self.db_pool, &resolved_trace_id)?;
        let batch_outcome = JobRepository::upsert_job_postings_batch(
            &self.db_pool,
            &job_postings,
            &resolved_trace_id,
        )?;

        Ok(CrawlAndRankSummary {
            total_fetched,
            filtered_count,
            ranked_count: job_postings.len(),
            detail_scraped,
            inserted_count: batch_outcome.inserted_count,
            updated_count: batch_outcome.updated_count,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use axum::extract::{Path, Query, State};
    use axum::http::{header, StatusCode};
    use axum::response::Html as AxumHtml;
    use axum::routing::{get, post};
    use axum::{Form, Router};
    use serde::Deserialize;
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::EnvFilter;

    use super::*;
    use crate::crawlers::CrawlConfig;
    use crate::repositories::{open_in_memory_pool, JobRepository};

    /// 테스트 중 `tracing` 로그 출력을 메모리 버퍼에 캡처하기 위한 공유 라이터.
    #[derive(Clone)]
    struct TestLogBuffer(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for TestLogBuffer {
        /// 바이트 슬라이스를 공유 테스트 버퍼에 기록합니다.
        ///
        /// - 목적: 경고/에러 코드 및 `trace_id` 전파 여부를 문자열 단언으로 검증합니다.
        /// - 입력/인자: `buf` - 기록할 UTF-8 바이트 슬라이스
        /// - 반환값: 기록된 바이트 길이
        /// - 에러: 뮤텍스 잠금 실패 시 패닉
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .expect("테스트 로그 버퍼 잠금 실패")
                .extend_from_slice(buf);
            Ok(buf.len())
        }

        /// 출력 버퍼를 플러시합니다.
        ///
        /// - 목적: `std::io::Write` 계약을 충족합니다.
        /// - 입력/인자: 없음
        /// - 반환값: `Ok(())`
        /// - 에러: 없음
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// 테스트용 로컬 Axum 목 HTTP 서버를 `127.0.0.1:0`에 기동하고 `(base_url, JoinHandle)`을 반환합니다.
    ///
    /// - 목적: 외부 네트워크 없이 3사 목록/상세 크롤링 종단간 파이프라인을 결정적으로 테스트합니다.
    /// - 입력/인자: `app` - 라우트가 구성된 `axum::Router`
    /// - 반환값: `(http://127.0.0.1:{port}, JoinHandle)`
    /// - 에러: 소켓 바인딩 실패 시 패닉
    async fn spawn_mock_server(app: Router) -> (String, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("테스트 목 서버 바인딩 실패");
        let addr = listener.local_addr().expect("로컬 주소 조회 실패");
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (format!("http://{addr}"), handle)
    }

    /// 3사 엔드포인트를 지정된 로컬 목 서버 주소로 연결하는 테스트용 `CrawlConfig`를 생성합니다.
    ///
    /// - 목적: 모든 플랫폼 요청이 로컬 목 서버로 라우팅되도록 설정합니다.
    /// - 입력/인자: `base_url` - 목 서버 기본 URL
    /// - 반환값: 구성된 `CrawlConfig`
    /// - 에러: 없음
    fn mock_crawl_config(base_url: &str) -> CrawlConfig {
        CrawlConfig {
            saramin_base_url: base_url.to_string(),
            jobkorea_base_url: base_url.to_string(),
            incruit_search_base_url: base_url.to_string(),
            incruit_job_base_url: base_url.to_string(),
            max_concurrent_requests: 6,
            request_timeout: Duration::from_secs(5),
        }
    }

    /// 테스트용 인메모리 DB에 기본 직무 프로필을 생성하고 생성된 `id` 및 `JobProfile`을 반환합니다.
    ///
    /// - 목적: `execute_crawl_and_rank`와 `execute_rank_and_persist_from_queries` 테스트 픽스처를 준비합니다.
    /// - 입력/인자: `pool` - 인메모리 DB 풀, `search_keywords` - 프로필 검색 키워드, `tech_tags` - 프로필 기술 스택
    /// - 반환값: `(profile_id, 저장된 JobProfile)`
    /// - 에러: DB 생성·조회 실패 시 패닉
    fn seed_test_profile(
        pool: &DbPool,
        search_keywords: Vec<String>,
        tech_tags: Vec<String>,
    ) -> (i64, JobProfile) {
        let draft = JobProfile {
            id: None,
            profile_name: "Rust 주니어 백엔드 프로필".to_string(),
            portfolio_url: "https://github.com/jobpilot-test".to_string(),
            tech_tags,
            search_keywords,
            saramin_resume_title: Some("러스트 백엔드 이력서".to_string()),
            jobkorea_resume_title: Some("백엔드 개발자 이력서".to_string()),
            incruit_resume_title: None,
            career_filter: crate::models::CareerFilter::default(),
            requires_tech_stack: true,
            is_active: true,
            created_at: None,
            updated_at: None,
        };
        let profile_id = ProfileRepository::create_profile(pool, &draft, "trace-seed-profile")
            .expect("테스트 프로필 생성 실패");
        let saved = ProfileRepository::get_profile_by_id(pool, profile_id, "trace-seed-profile")
            .expect("테스트 프로필 조회 실패")
            .expect("생성한 테스트 프로필이 존재해야 합니다");
        (profile_id, saved)
    }

    /// 테스트용 `RawJobItem` 생성 헬퍼.
    ///
    /// - 목적: 시나리오 4·5·산출물 테스트용 원시 공고 더미를 간결하게 조립합니다.
    /// - 입력/인자: `platform` - 플랫폼명, `external_id` - 외부 공고 ID, `company_name` - 기업명, `title` - 공고 제목
    /// - 반환값: 구성된 `RawJobItem`
    /// - 에러: 없음
    fn make_raw_item(
        platform: &str,
        external_id: &str,
        company_name: &str,
        title: &str,
    ) -> RawJobItem {
        RawJobItem {
            platform: platform.to_string(),
            external_id: external_id.to_string(),
            company_name: company_name.to_string(),
            title: title.to_string(),
            detail_url: format!("https://example.invalid/{platform}/{external_id}"),
            deadline: Some("2026-12-31".to_string()),
            applicants_count: 10,
            location: Some("서울".to_string()),
        }
    }

    /// 사람인 검색 쿼리 파라미터 역직렬화용 구조체.
    #[derive(Deserialize)]
    struct SaraminSearchQuery {
        /// 검색 키워드(`searchword`).
        searchword: Option<String>,
    }

    /// 인크루트 검색 쿼리 파라미터 역직렬화용 구조체.
    #[derive(Deserialize)]
    struct IncruitSearchQuery {
        /// 검색 키워드(`kw`).
        kw: Option<String>,
    }

    /// 사람인 상세 쿼리 파라미터 역직렬화용 구조체.
    #[derive(Deserialize)]
    struct SaraminDetailQuery {
        /// 공고 식별자(`rec_idx`).
        rec_idx: Option<String>,
    }

    /// 종단간 `execute_crawl_and_rank`가 프로필 조회, 키워드 중복 제거, 3사 병렬 수집, 라운드로빈 교차 배치, 1차 필터링, RRF 랭킹, Lazy 상세 보강, `match_score`, DB Upsert를 일괄 완결하는지 검증합니다.
    ///
    /// - 목적: M1~M3 전체 컴포넌트가 `CrawlService` 오케스트레이션 아래 실제 SQLite와 로컬 목 HTTP 서버로 정확히 연동됨을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[tokio::test]
    async fn test_e2e_execute_crawl_and_rank_full_pipeline() {
        #[derive(Default)]
        struct CrawlCounters {
            saramin_list_hits: AtomicUsize,
            jobkorea_list_hits: AtomicUsize,
            incruit_list_hits: AtomicUsize,
            detail_hits: AtomicUsize,
        }

        let counters = Arc::new(CrawlCounters::default());

        let app = Router::new()
            // 사람인 목록 GET: "백엔드"에서는 sr-drop(KDT), sr-1, sr-2 반환 / "Rust"에서는 sr-1만 반환
            .route(
                "/zf_user/search",
                get(
                    |State(st): State<Arc<CrawlCounters>>,
                     Query(q): Query<SaraminSearchQuery>| async move {
                        st.saramin_list_hits.fetch_add(1, Ordering::SeqCst);
                        let kw = q.searchword.unwrap_or_default();
                        if kw == "Rust" {
                            AxumHtml(
                                r#"<html><body>
                                <div class="item_recruit" value="sr-1">
                                    <h2 class="job_tit"><a href="/zf_user/jobs/relay/view?rec_idx=sr-1">Rust 백엔드 주니어 개발자</a></h2>
                                    <strong class="corp_name"><a>러스트코어</a></strong>
                                    <div class="job_condition"><span>서울 강남구</span></div>
                                    <div class="job_date"><span class="date">~12/31</span></div>
                                </div>
                                </body></html>"#,
                            )
                        } else {
                            AxumHtml(
                                r#"<html><body>
                                <div class="item_recruit" value="sr-drop">
                                    <h2 class="job_tit"><a href="/zf_user/jobs/relay/view?rec_idx=sr-drop">KDT 풀스택 부트캠프</a></h2>
                                    <strong class="corp_name"><a>교육센터</a></strong>
                                    <div class="job_condition"><span>서울</span></div>
                                    <div class="job_date"><span class="date">상시채용</span></div>
                                </div>
                                <div class="item_recruit" value="sr-1">
                                    <h2 class="job_tit"><a href="/zf_user/jobs/relay/view?rec_idx=sr-1">Rust 백엔드 주니어 개발자</a></h2>
                                    <strong class="corp_name"><a>러스트코어</a></strong>
                                    <div class="job_condition"><span>서울 강남구</span></div>
                                    <div class="job_date"><span class="date">~12/31</span></div>
                                </div>
                                <div class="item_recruit" value="sr-2">
                                    <h2 class="job_tit"><a href="/zf_user/jobs/relay/view?rec_idx=sr-2">신입 서버 엔지니어</a></h2>
                                    <strong class="corp_name"><a>서버랩</a></strong>
                                    <div class="job_condition"><span>경기 성남시</span></div>
                                    <div class="job_date"><span class="date">~12/30</span></div>
                                </div>
                                </body></html>"#,
                            )
                        }
                    },
                ),
            )
            // 잡코리아 목록 POST: "백엔드"에서는 jk-drop(7년차 이상 팀장), jk-1 / "Rust"에서는 jk-1 반환
            .route(
                "/Recruit/Home/_GI_List/",
                post(
                    |State(st): State<Arc<CrawlCounters>>,
                     Form(form): Form<HashMap<String, String>>| async move {
                        st.jobkorea_list_hits.fetch_add(1, Ordering::SeqCst);
                        let kw = form
                            .get("condition[textinclude]")
                            .cloned()
                            .unwrap_or_default();
                        if kw == "Rust" {
                            AxumHtml(
                                r#"<html><body><table>
                                <tr class="devloopArea">
                                    <td><button class="dev-scrap" data-brazeinfo="Rust 백엔드 플랫폼|jk-1|1|2026-12-01|2026-12-31|클라우드코|m"></button></td>
                                    <td class="tplTit"><p class="etc"><span class="cell">서울 서초구</span></p></td>
                                </tr>
                                </table></body></html>"#,
                            )
                        } else {
                            AxumHtml(
                                r#"<html><body><table>
                                <tr class="devloopArea">
                                    <td><button class="dev-scrap" data-brazeinfo="7년차 이상 팀장 백엔드|jk-drop|1|2026-12-01|2026-12-31|시니어컴퍼니|m"></button></td>
                                    <td class="tplTit"><p class="etc"><span class="cell">서울</span></p></td>
                                </tr>
                                <tr class="devloopArea">
                                    <td><button class="dev-scrap" data-brazeinfo="Rust 백엔드 플랫폼|jk-1|1|2026-12-01|2026-12-31|클라우드코|m"></button></td>
                                    <td class="tplTit"><p class="etc"><span class="cell">서울 서초구</span></p></td>
                                </tr>
                                </table></body></html>"#,
                            )
                        }
                    },
                ),
            )
            // 인크루트 목록 GET (EUC-KR 바이트 응답)
            .route(
                "/list/search.asp",
                get(
                    |State(st): State<Arc<CrawlCounters>>,
                     Query(q): Query<IncruitSearchQuery>| async move {
                        st.incruit_list_hits.fetch_add(1, Ordering::SeqCst);
                        let kw = q.kw.unwrap_or_default();
                        let html = if kw == "Rust" {
                            r#"<html><body>
                            <ul class="c_row" jobno="inc-1">
                                <div class="cell_first"><a class="cpname">인크루트테크</a></div>
                                <div class="cell_mid">
                                    <div class="cl_top"><a href="https://job.incruit.com/jobdb_info/jobpost.asp?job=inc-1">Rust 백엔드 신입</a></div>
                                    <div class="cl_md"><span>서울 마포구</span></div>
                                    <div class="cl_btm"><span>~12.28</span></div>
                                </div>
                            </ul>
                            </body></html>"#
                        } else {
                            r#"<html><body></body></html>"#
                        };
                        let (cow, _, _) = encoding_rs::EUC_KR.encode(html);
                        (
                            StatusCode::OK,
                            [(header::CONTENT_TYPE, "text/html; charset=euc-kr")],
                            cow.into_owned(),
                        )
                    },
                ),
            )
            // 사람인 1차 상세 (짧은 본문 -> view-detail 폴백 유도)
            .route(
                "/zf_user/jobs/relay/view",
                get(|| async move {
                    AxumHtml("<html><body><iframe id=\"iframe_content_0\"></iframe></body></html>")
                }),
            )
            // 사람인 2차 폴백 상세
            .route(
                "/zf_user/jobs/relay/view-detail",
                get(
                    |State(st): State<Arc<CrawlCounters>>,
                     Query(q): Query<SaraminDetailQuery>| async move {
                        st.detail_hits.fetch_add(1, Ordering::SeqCst);
                        if q.rec_idx.as_deref() == Some("sr-1") {
                            AxumHtml(
                                r#"<html><body><div class="user_content">
                                Rust, PostgreSQL, Docker 기반 백엔드 개발. 100% 풀재택 원격근무 지원.
                                </div></body></html>"#,
                            )
                        } else {
                            AxumHtml(
                                r#"<html><body><div class="user_content">
                                일반 출근 백엔드 서버 개발 포지션 (Java, Spring)
                                </div></body></html>"#,
                            )
                        }
                    },
                ),
            )
            // 잡코리아 상세
            .route(
                "/Recruit/GI_Read/:id",
                get(
                    |State(st): State<Arc<CrawlCounters>>, Path(_id): Path<String>| async move {
                        st.detail_hits.fetch_add(1, Ordering::SeqCst);
                        AxumHtml(
                            r#"<html><body><div data-jobview-section="recruitment_info">
                            Rust, Docker 기반 분산 서버 개발. 주 2일 재택근무 하이브리드 근무.
                            </div></body></html>"#,
                        )
                    },
                ),
            )
            // 인크루트 상세 (EUC-KR 바이트 응답)
            .route(
                "/jobdb_info/jobpost.asp",
                get(|State(st): State<Arc<CrawlCounters>>| async move {
                    st.detail_hits.fetch_add(1, Ordering::SeqCst);
                    let html = r#"<html><body><div class="jc_detail_view">
                    Rust 백엔드 주니어 개발자 모집 (서울 근무)
                    </div></body></html>"#;
                    let (cow, _, _) = encoding_rs::EUC_KR.encode(html);
                    (
                        StatusCode::OK,
                        [(header::CONTENT_TYPE, "text/html; charset=euc-kr")],
                        cow.into_owned(),
                    )
                }),
            )
            .with_state(Arc::clone(&counters));

        let (base_url, server_handle) = spawn_mock_server(app).await;
        let pool = open_in_memory_pool("trace-e2e-pool").expect("인메모리 DB 생성 실패");

        // 중복 및 공백 키워드(" 백엔드 ") 포함 -> 2개 고유 키워드("백엔드", "Rust")만 크롤링되어야 합니다.
        let (profile_id, _profile) = seed_test_profile(
            &pool,
            vec![
                "백엔드".to_string(),
                "Rust".to_string(),
                " 백엔드 ".to_string(),
                "   ".to_string(),
            ],
            vec![
                "Rust".to_string(),
                "PostgreSQL".to_string(),
                "Docker".to_string(),
            ],
        );

        let mut e2e_settings =
            SettingsRepository::get_settings(&pool, "trace-e2e-settings").expect("기본 설정 조회");
        e2e_settings.blacklist_keywords = vec!["KDT".to_string(), "국비".to_string()];
        SettingsRepository::update_settings(&pool, &e2e_settings, "trace-e2e-settings-upd")
            .expect("테스트 블랙리스트 설정 저장");

        let manager = CrawlManager::with_config(mock_crawl_config(&base_url))
            .expect("테스트 CrawlManager 생성 실패");
        let service = CrawlService::with_crawl_manager(pool.clone(), manager);

        let summary = service
            .execute_crawl_and_rank(profile_id, "trace-e2e-01")
            .await
            .expect("종단간 크롤링 및 랭킹 파이프라인은 성공해야 합니다");

        server_handle.abort();

        // 고유 키워드 2개에 대해서만 활성 플랫폼(사람인·잡코리아) 각 2회 호출, 인크루트 0회 호출 확인
        assert_eq!(counters.saramin_list_hits.load(Ordering::SeqCst), 2);
        assert_eq!(counters.jobkorea_list_hits.load(Ordering::SeqCst), 2);
        assert_eq!(counters.incruit_list_hits.load(Ordering::SeqCst), 0);

        // 총 수집: "백엔드"(sr-drop, sr-1, sr-2, jk-drop, jk-1 = 5건) + "Rust"(sr-1, jk-1 = 2건) = 7건
        assert_eq!(summary.total_fetched, 7);
        // 1차 필터 탈락: sr-drop(KDT), jk-drop(7년차 이상 팀장) = 2건
        assert_eq!(summary.filtered_count, 2);
        // 중복 제거 후 유효 후보: sr-1, sr-2, jk-1 = 3건
        assert_eq!(summary.ranked_count, 3);
        assert_eq!(summary.detail_scraped, 3);
        assert_eq!(counters.detail_hits.load(Ordering::SeqCst), 3);
        assert_eq!(summary.inserted_count, 3);
        assert_eq!(summary.updated_count, 0);

        let persisted = JobRepository::get_job_postings(
            &pool,
            Some(profile_id),
            None,
            None,
            Some("match_score"),
            "trace-e2e-check",
        )
        .expect("저장된 공고 조회 실패");

        assert_eq!(persisted.len(), 3);
        // 2개 쿼리 모두 노출(RRF 최고) + 풀재택(+15) + 3개 스택 일치(+15) = 100점
        assert_eq!(persisted[0].external_id, "sr-1");
        assert_eq!(persisted[0].is_remote, 2);
        assert_eq!(persisted[0].match_score, 100);
        assert_eq!(persisted[0].status, JobStatus::NEW);
        assert_eq!(persisted[0].profile_id, Some(profile_id));

        // 2개 쿼리 모두 2위 노출(RRF 정규화 (61/62)*70 ≈ 68.87) + 하이브리드(+8) + 2개 스택 일치(+10) = 86.87 -> 반올림 87점
        assert_eq!(persisted[1].external_id, "jk-1");
        assert_eq!(persisted[1].is_remote, 1);
        assert_eq!(persisted[1].match_score, 87);
    }

    /// [시나리오 4] 이미 `JobStatus::APPLIED`(`applied_at` 포함)로 저장된 공고를 재수집·랭킹·Upsert할 때 `status`와 `applied_at` 및 기존 메타데이터가 덮어쓰이지 않고 보존되며 `updated_count`에 집계되지 않음을 검증합니다.
    ///
    /// - 목적: 지원 완료 공고 보호(`WHERE job_postings.status != 'APPLIED'`)와 일반 `NEW` 공고 정상 갱신이 동시에 성립함을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[tokio::test]
    async fn test_scenario4_preserves_applied_status_while_updating_new_postings() {
        let app = Router::new()
            .route(
                "/zf_user/jobs/relay/view",
                get(|| async move {
                    AxumHtml(
                        r#"<html><body><div class="user_content">
                        Rust 및 PostgreSQL 백엔드 API 개발. 재택근무 가능(풀재택).
                        </div></body></html>"#,
                    )
                }),
            )
            .route(
                "/Recruit/GI_Read/:id",
                get(|| async move {
                    AxumHtml(
                        r#"<html><body><div data-jobview-section="recruitment_info">
                        Rust, Docker 기반 백엔드 개발.
                        </div></body></html>"#,
                    )
                }),
            )
            .route(
                "/jobdb_info/jobpost.asp",
                get(|| async move {
                    let html = r#"<html><body><div class="jc_detail_view">Rust 신규</div></body></html>"#;
                    let (cow, _, _) = encoding_rs::EUC_KR.encode(html);
                    (
                        StatusCode::OK,
                        [(header::CONTENT_TYPE, "text/html; charset=euc-kr")],
                        cow.into_owned(),
                    )
                }),
            );

        let (base_url, server_handle) = spawn_mock_server(app).await;
        let pool = open_in_memory_pool("trace-s4-pool").expect("인메모리 DB 생성 실패");
        let (profile_id, profile) = seed_test_profile(
            &pool,
            vec!["백엔드".to_string()],
            vec!["Rust".to_string(), "PostgreSQL".to_string()],
        );
        let settings = SettingsRepository::get_settings(&pool, "trace-s4-settings")
            .expect("기본 설정 조회 실패");

        // 기존 공고 2건 선저장: 1) APPLIED 상태 공고, 2) NEW 상태 공고
        let applied_initial = JobPosting {
            id: None,
            platform: "SARAMIN".to_string(),
            external_id: "ap-1".to_string(),
            profile_id: Some(profile_id),
            company_name: "지원완료기업".to_string(),
            title: "기존 지원완료 공고".to_string(),
            detail_url: "https://example.invalid/SARAMIN/ap-1".to_string(),
            deadline: Some("2026-12-20".to_string()),
            applicants_count: 5,
            is_remote: 0,
            location: Some("서울".to_string()),
            tech_tags: vec!["Rust".to_string()],
            rrf_score: 0.01,
            match_score: 45,
            status: JobStatus::NEW,
            applied_at: None,
            created_at: None,
            updated_at: None,
        };
        let applied_id =
            JobRepository::upsert_job_posting(&pool, &applied_initial, "trace-s4-seed-1")
                .expect("기존 공고 1 저장 실패");
        JobRepository::update_job_status(
            &pool,
            applied_id,
            JobStatus::APPLIED,
            Some("2026-12-01 09:30:00"),
            "trace-s4-apply",
        )
        .expect("APPLIED 상태 전환 실패");

        let new_initial = JobPosting {
            id: None,
            platform: "JOBKOREA".to_string(),
            external_id: "nw-2".to_string(),
            profile_id: Some(profile_id),
            company_name: "기존기업".to_string(),
            title: "갱신 전 신규 공고".to_string(),
            detail_url: "https://example.invalid/JOBKOREA/nw-2".to_string(),
            deadline: None,
            applicants_count: 1,
            is_remote: 0,
            location: Some("서울".to_string()),
            tech_tags: Vec::new(),
            rrf_score: 0.01,
            match_score: 10,
            status: JobStatus::NEW,
            applied_at: None,
            created_at: None,
            updated_at: None,
        };
        let new_id = JobRepository::upsert_job_posting(&pool, &new_initial, "trace-s4-seed-2")
            .expect("기존 공고 2 저장 실패");

        // 재수집 입력: ap-1(제목 변경 시도), nw-2(제목 변경), ins-3(완전 신규)
        let query_results = vec![QueryCrawlResult {
            query: "백엔드".to_string(),
            items: vec![
                make_raw_item("SARAMIN", "ap-1", "변경기업명", "덮어쓰기 시도 제목"),
                make_raw_item("JOBKOREA", "nw-2", "갱신기업명", "갱신된 신규 공고"),
                make_raw_item("INCRUIT", "ins-3", "신규기업", "신규 인크루트 공고"),
            ],
        }];

        let manager = CrawlManager::with_config(mock_crawl_config(&base_url))
            .expect("테스트 CrawlManager 생성 실패");
        let service = CrawlService::with_crawl_manager(pool.clone(), manager);

        let summary = service
            .execute_rank_and_persist_from_queries(
                &profile,
                &settings,
                &query_results,
                "trace-s4-run",
            )
            .await
            .expect("시나리오 4 오케스트레이션은 성공해야 합니다");

        server_handle.abort();

        // 요약 집계 검증: ins-3 1건 삽입, nw-2 1건 갱신, ap-1은 보존되어 updated_count에서 제외
        assert_eq!(summary.total_fetched, 3);
        assert_eq!(summary.filtered_count, 0);
        assert_eq!(summary.ranked_count, 3);
        assert_eq!(summary.inserted_count, 1);
        assert_eq!(summary.updated_count, 1);

        // APPLIED 공고 불변성 검증
        let reloaded_applied = JobRepository::get_job_by_id(&pool, applied_id, "trace-s4-verify-1")
            .expect("APPLIED 공고 재조회 실패")
            .expect("APPLIED 공고가 존재해야 합니다");
        assert_eq!(reloaded_applied.status, JobStatus::APPLIED);
        assert_eq!(
            reloaded_applied.applied_at.as_deref(),
            Some("2026-12-01 09:30:00")
        );
        assert_eq!(reloaded_applied.title, "기존 지원완료 공고");
        assert_eq!(reloaded_applied.company_name, "지원완료기업");
        assert_eq!(reloaded_applied.match_score, 45);

        // NEW 공고 정상 갱신 검증
        let reloaded_new = JobRepository::get_job_by_id(&pool, new_id, "trace-s4-verify-2")
            .expect("NEW 공고 재조회 실패")
            .expect("NEW 공고가 존재해야 합니다");
        assert_eq!(reloaded_new.status, JobStatus::NEW);
        assert_eq!(reloaded_new.title, "갱신된 신규 공고");
        assert_eq!(reloaded_new.company_name, "갱신기업명");
        assert!(reloaded_new.match_score > 10);
    }

    /// [시나리오 5] 미존재 `profile_id`(`PROFILE_FIELD_NOT_FOUND`), 빈 키워드(`RANK_WARN_EMPTY_INPUT`), 전원 블랙리스트 탈락(`FILTER_WARN_ALL_DROPPED`만 기록, `RANK_WARN_EMPTY_INPUT` 미기록)을 검증합니다.
    ///
    /// - 목적: 예외적·경계 입력에서도 패닉 없이 규격화된 에러 코드와 경고 로그가 정확히 분리 출력됨을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[test]
    fn test_scenario5_profile_not_found_empty_keywords_and_all_blacklisted_warnings() {
        let _tracing_guard = trace_util::lock_tracing_for_test();
        let buffer = Arc::new(Mutex::new(Vec::new()));
        let writer = TestLogBuffer(Arc::clone(&buffer));

        let subscriber = tracing_subscriber::registry()
            .with(EnvFilter::new("info"))
            .with(trace_util::TraceIdLayer)
            .with(
                tracing_subscriber::fmt::layer()
                    .with_ansi(false)
                    .with_writer(move || writer.clone())
                    .event_format(trace_util::JobPilotLogFormatter),
            );

        tracing::subscriber::with_default(subscriber, || {
            tracing::callsite::rebuild_interest_cache();
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("테스트 Tokio 런타임 생성 실패");

            rt.block_on(async {
                let pool = open_in_memory_pool("trace-s5-pool").expect("인메모리 DB 생성 실패");
                let manager = CrawlManager::with_config(mock_crawl_config("http://127.0.0.1:1"))
                    .expect("테스트 CrawlManager 생성 실패");
                let service = CrawlService::with_crawl_manager(pool.clone(), manager);

                // 1) 미존재 profile_id -> PROFILE_FIELD_NOT_FOUND
                let not_found_err = service
                    .execute_crawl_and_rank(9999, "trace-s5-missing")
                    .await
                    .expect_err("미존재 profile_id는 에러를 반환해야 합니다");
                let err_resp = not_found_err.to_response();
                assert_eq!(err_resp.code, "PROFILE_FIELD_NOT_FOUND");
                assert_eq!(err_resp.trace_id, "trace-s5-missing");

                // 2) 전원 블랙리스트 탈락 -> Ok(ranked_count == 0) + FILTER_WARN_ALL_DROPPED만 기록 (RANK_WARN_EMPTY_INPUT 미출력)
                let (_pid_valid, profile_valid) = seed_test_profile(
                    &pool,
                    vec!["백엔드".to_string()],
                    vec!["Rust".to_string()],
                );
                let mut settings = SettingsRepository::get_settings(&pool, "trace-s5-settings")
                    .expect("기본 설정 조회 실패");
                settings.blacklist_keywords = vec!["KDT".to_string(), "국비".to_string()];

                let all_bad_queries = vec![QueryCrawlResult {
                    query: "백엔드".to_string(),
                    items: vec![
                        make_raw_item("SARAMIN", "bad-1", "부트캠프", "KDT 풀스택 과정"),
                        make_raw_item("JOBKOREA", "bad-2", "아카데미", "국비지원 백엔드"),
                        make_raw_item("INCRUIT", "bad-3", "시니어사", "7년차 이상 팀장"),
                    ],
                }];

                let dropped_summary = service
                    .execute_rank_and_persist_from_queries(
                        &profile_valid,
                        &settings,
                        &all_bad_queries,
                        "trace-s5-all-dropped",
                    )
                    .await
                    .expect("전원 블랙리스트 탈락 시 패닉 없이 Ok를 반환해야 합니다");

                assert_eq!(dropped_summary.total_fetched, 3);
                assert_eq!(dropped_summary.filtered_count, 3);
                assert_eq!(dropped_summary.ranked_count, 0);
                assert_eq!(dropped_summary.detail_scraped, 0);
                assert_eq!(dropped_summary.inserted_count, 0);
                assert_eq!(dropped_summary.updated_count, 0);

                // 전원 탈락 직후 로그 버퍼를 점검해 RANK_WARN_EMPTY_INPUT이 오출력되지 않았는지 확인합니다.
                let after_drop_log =
                    String::from_utf8(buffer.lock().expect("로그 버퍼 잠금 실패").clone())
                        .expect("UTF-8 로그 변환 실패");
                assert!(
                    after_drop_log.contains("FILTER_WARN_ALL_DROPPED"),
                    "FILTER_WARN_ALL_DROPPED 경고가 기록되어야 합니다:\n{after_drop_log}"
                );
                assert!(
                    after_drop_log.contains("trace-s5-all-dropped"),
                    "trace_id가 유지되어야 합니다:\n{after_drop_log}"
                );
                assert!(
                    !after_drop_log.contains("RANK_WARN_EMPTY_INPUT"),
                    "전원 필터 탈락 분기에서는 RANK_WARN_EMPTY_INPUT이 중복 기록되면 안 됩니다:\n{after_drop_log}"
                );

                // 3) 빈 검색 키워드 프로필 -> Ok(0건) + RANK_WARN_EMPTY_INPUT 경고 기록
                let (empty_kw_pid, _empty_profile) = seed_test_profile(
                    &pool,
                    vec!["  ".to_string(), "".to_string()],
                    vec!["Rust".to_string()],
                );
                let empty_kw_summary = service
                    .execute_crawl_and_rank(empty_kw_pid, "trace-s5-empty-kw")
                    .await
                    .expect("빈 키워드 프로필은 경고 후 Ok 0건을 반환해야 합니다");
                assert_eq!(empty_kw_summary, empty_crawl_and_rank_summary());
            });
        });

        let final_log = String::from_utf8(buffer.lock().expect("로그 버퍼 잠금 실패").clone())
            .expect("UTF-8 로그 변환 실패");
        assert!(
            final_log.contains("RANK_WARN_EMPTY_INPUT")
                && final_log.contains("trace-s5-empty-kw"),
            "빈 키워드 프로필 실행 시 RANK_WARN_EMPTY_INPUT과 trace_id가 기록되어야 합니다:\n{final_log}"
        );
    }

    /// `detail_scrape_limit`(`20..=30` 클램핑 포함)에 따라 RRF 상위 제한 건수만 `fetch_details_lazy`가 호출되고 전체 유효 공고는 모두 DB에 Upsert되는지 검증합니다.
    ///
    /// - 목적: 대량 공고 수집 시에도 상세 크롤링 비용이 상위 20~30건으로 상한 제한됨을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 실패 시 패닉
    #[tokio::test]
    async fn test_detail_scrape_limit_caps_lazy_fetches_while_upserting_all_ranked() {
        let detail_hits = Arc::new(AtomicUsize::new(0));
        let app = Router::new()
            .route(
                "/zf_user/jobs/relay/view",
                get(|State(hits): State<Arc<AtomicUsize>>| async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    AxumHtml(
                        r#"<html><body><div class="user_content">
                        Rust 백엔드 서버 개발, 100% 풀재택 근무 지원.
                        </div></body></html>"#,
                    )
                }),
            )
            .with_state(Arc::clone(&detail_hits));

        let (base_url, server_handle) = spawn_mock_server(app).await;
        let pool = open_in_memory_pool("trace-limit-pool").expect("인메모리 DB 생성 실패");
        let (_pid, profile) = seed_test_profile(
            &pool,
            vec!["Rust".to_string()],
            vec!["Rust".to_string()],
        );
        let settings = SettingsRepository::get_settings(&pool, "trace-limit-settings")
            .expect("기본 설정 조회 실패");

        // 25건 유효 공고 생성 및 상한 테스트(5 -> 20 클램핑 확인)
        let items: Vec<RawJobItem> = (1..=25)
            .map(|idx| {
                make_raw_item(
                    "SARAMIN",
                    &format!("lim-{idx}"),
                    &format!("테스트기업{idx}"),
                    &format!("Rust 주니어 백엔드 공고 {idx}"),
                )
            })
            .collect();
        let query_results = vec![QueryCrawlResult {
            query: "Rust".to_string(),
            items,
        }];

        let manager = CrawlManager::with_config(mock_crawl_config(&base_url))
            .expect("테스트 CrawlManager 생성 실패");
        // 5 전달 시 하한 20으로 클램핑되는지도 함께 검증합니다.
        let service = CrawlService::with_crawl_manager(pool.clone(), manager)
            .with_detail_scrape_limit(5);
        assert_eq!(service.detail_scrape_limit, 20);

        let summary = service
            .execute_rank_and_persist_from_queries(
                &profile,
                &settings,
                &query_results,
                "trace-limit-20",
            )
            .await
            .expect("상세 상한 제한 파이프라인은 성공해야 합니다");

        server_handle.abort();

        assert_eq!(summary.total_fetched, 25);
        assert_eq!(summary.filtered_count, 0);
        assert_eq!(summary.ranked_count, 25);
        assert_eq!(summary.detail_scraped, 20);
        assert_eq!(detail_hits.load(Ordering::SeqCst), 20);
        assert_eq!(summary.inserted_count, 25);
        assert_eq!(summary.updated_count, 0);
    }

    /// [필수 실측 산출물] 다중 검색어(`"백엔드"`, `"Rust"`) 더미 입력 기준 정렬된 `RankedJobCandidate` JSON 덤프 2건 및 SQLite Upsert 완료 후 `CrawlAndRankSummary` JSON 덤프 1건을 출력·검증합니다.
    ///
    /// - 목적: `TASK_SPEC.md` 5.2절 필수 산출물 2종을 테스트 실행(`--nocapture`)에서 재현 가능한 실측 JSON으로 출력하고 구조적 정합성을 검증합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 단언 또는 JSON 직렬화 실패 시 패닉
    #[tokio::test]
    async fn test_mandatory_deliverables_ranked_candidates_and_summary_json_dumps() {
        let app = Router::new()
            .route(
                "/zf_user/jobs/relay/view",
                get(|| async move {
                    AxumHtml(
                        r#"<html><body><div class="user_content">
                        Rust, PostgreSQL, Docker 기반 백엔드 API 개발. 풀재택 지원.
                        </div></body></html>"#,
                    )
                }),
            )
            .route(
                "/Recruit/GI_Read/:id",
                get(|| async move {
                    AxumHtml(
                        r#"<html><body><div data-jobview-section="recruitment_info">
                        Rust, Docker 기반 분산 서버 개발. 주 2일 재택근무 하이브리드.
                        </div></body></html>"#,
                    )
                }),
            );

        let (base_url, server_handle) = spawn_mock_server(app).await;
        let pool = open_in_memory_pool("trace-deliv-pool").expect("인메모리 DB 생성 실패");
        let (_pid, profile) = seed_test_profile(
            &pool,
            vec!["백엔드".to_string(), "Rust".to_string()],
            vec![
                "Rust".to_string(),
                "PostgreSQL".to_string(),
                "Docker".to_string(),
            ],
        );
        let mut settings = SettingsRepository::get_settings(&pool, "trace-deliv-settings")
            .expect("기본 설정 조회 실패");
        settings.blacklist_keywords = vec!["KDT".to_string(), "국비".to_string()];

        let query_results = vec![
            QueryCrawlResult {
                query: "백엔드".to_string(),
                items: vec![
                    make_raw_item("SARAMIN", "deliv-drop-kdt", "교육기관", "KDT 풀스택 부트캠프"),
                    make_raw_item("SARAMIN", "deliv-top-1", "로켓서버", "Rust 주니어 백엔드 개발자"),
                    make_raw_item("JOBKOREA", "deliv-top-2", "클라우드랩", "신입 Rust 플랫폼 엔지니어"),
                ],
            },
            QueryCrawlResult {
                query: "Rust".to_string(),
                items: vec![
                    make_raw_item("JOBKOREA", "deliv-drop-senior", "시니어사", "7년차 이상 팀장 백엔드"),
                    make_raw_item("JOBKOREA", "deliv-top-2", "클라우드랩", "신입 Rust 플랫폼 엔지니어"),
                    make_raw_item("SARAMIN", "deliv-top-1", "로켓서버", "Rust 주니어 백엔드 개발자"),
                ],
            },
        ];

        // 산출물 1: 1차 하드 룰 컷 + RRF 점수 산출된 상위 2건 RankedJobCandidate JSON 덤프
        let filter_service = FilterService::new();
        let ranking_service = RankingService::new();
        let (filtered_queries, total_fetched, filtered_count) = filter_service
            .filter_query_results(
                &query_results,
                &settings.blacklist_keywords,
                "trace-deliverable-1",
            )
            .expect("산출물 1 필터링 실패");
        assert_eq!(total_fetched, 6);
        assert_eq!(filtered_count, 2);

        let ranked_candidates = ranking_service
            .rank_candidates(&filtered_queries, "trace-deliverable-1")
            .expect("산출물 1 RRF 랭킹 실패");
        assert_eq!(ranked_candidates.len(), 2);

        // 두 후보 모두 1위(1/61) + 2위(1/62)로 동일 RRF 점수를 획득하고, query_ranks가 1-based로 기록되어야 합니다.
        let expected_rrf = (1.0 / 61.0) + (1.0 / 62.0);
        assert!((ranked_candidates[0].rrf_score - expected_rrf).abs() < 1e-12);
        assert!((ranked_candidates[1].rrf_score - expected_rrf).abs() < 1e-12);
        assert_eq!(ranked_candidates[0].query_ranks.len(), 2);
        assert_eq!(ranked_candidates[1].query_ranks.len(), 2);

        let ranked_json = serde_json::to_string_pretty(&ranked_candidates[..2])
            .expect("RankedJobCandidate JSON 직렬화 실패");
        println!("DELIVERABLE_1_RANKED_CANDIDATES_JSON=\n{ranked_json}");

        // 산출물 2: SQLite Upsert 완료 후 CrawlAndRankSummary JSON 덤프
        let manager = CrawlManager::with_config(mock_crawl_config(&base_url))
            .expect("테스트 CrawlManager 생성 실패");
        let service = CrawlService::with_crawl_manager(pool, manager);
        let summary = service
            .execute_rank_and_persist_from_queries(
                &profile,
                &settings,
                &query_results,
                "trace-deliverable-2",
            )
            .await
            .expect("산출물 2 파이프라인 실행 실패");

        server_handle.abort();

        assert_eq!(summary.total_fetched, 6);
        assert_eq!(summary.filtered_count, 2);
        assert_eq!(summary.ranked_count, 2);
        assert_eq!(summary.detail_scraped, 2);
        assert_eq!(summary.inserted_count, 2);
        assert_eq!(summary.updated_count, 0);

        let summary_json = serde_json::to_string_pretty(&summary)
            .expect("CrawlAndRankSummary JSON 직렬화 실패");
        println!("DELIVERABLE_2_CRAWL_AND_RANK_SUMMARY_JSON=\n{summary_json}");
    }
}
