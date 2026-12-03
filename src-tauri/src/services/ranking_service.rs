//! 다중 검색어 RRF(Reciprocal Rank Fusion) 앙상블 랭킹 및 최종 매칭 점수(0~100) 산출 서비스 모듈.

use std::collections::{HashMap, HashSet};

use crate::helpers::tech_stack_helper::canonicalize_tech_tag;
use crate::models::{JobPosting, QueryCrawlResult, RankedJobCandidate};
use crate::utils::error_util::{build_error_code, AppDomain, AppError, AppErrorResponse, UxTag};
use crate::utils::trace_util;

/// RRF(Reciprocal Rank Fusion) 표준 랭킹 상수 (`k = 60`).
#[allow(dead_code)] // Task 08 Tauri IPC 연결 전 binary crate(main.rs) 미호출 경로 경고 허용
pub const RRF_K: f64 = 60.0;

/// 최종 매칭 점수(`match_score`) 중 RRF 정규화 점수의 최대 배점 (`70점`).
#[allow(dead_code)] // Task 08 Tauri IPC 연결 전 binary crate(main.rs) 미호출 경로 경고 허용
pub const MAX_RRF_SCORE_POINTS: f64 = 70.0;

/// RRF 정렬 후 상세 페이지 Lazy 크롤링을 수행할 기본 상위 공고 건수 (`20~30` 범위).
#[allow(dead_code)] // Task 08 Tauri IPC 연결 전 binary crate(main.rs) 미호출 경로 경고 허용
pub const DEFAULT_DETAIL_SCRAPE_LIMIT: usize = 25;

/// 다중 검색어 RRF(k=60) 앙상블 랭킹 및 직무 프로필 기반 매칭 점수 산출을 담당하는 무상태 서비스.
///
/// - 목적: 여러 검색 키워드에서 수집된 중복 공고를 `(platform, external_id)` 기준으로 단일화해 RRF 점수를 합산하고,
///   상세 크롤링 이후 원격근무 형태와 기술 스택 일치도를 반영한 최종 `match_score`(0~100)를 계산합니다.
/// - 입력/인자: 내부 상태를 가지지 않는 단위 구조체
/// - 반환값: 해당 없음(서비스 구조체)
/// - 에러: 해당 없음
#[derive(Debug, Default, Clone)]
#[allow(dead_code)] // Task 08 Tauri IPC 연결 전 binary crate(main.rs) 미호출 경로 경고 허용
pub struct RankingService;

#[allow(dead_code)] // Task 08 Tauri IPC 연결 전 binary crate(main.rs) 미호출 경로 경고 허용
impl RankingService {
    /// 기본 `RankingService` 인스턴스를 생성합니다.
    ///
    /// - 목적: 오케스트레이션 서비스(`CrawlService`) 및 단위 테스트에서 RRF 랭킹 서비스를 초기화합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 생성된 `RankingService`
    /// - 에러: 없음
    pub fn new() -> Self {
        Self
    }

    /// 다중 검색어 수집 결과를 `(platform, external_id)` 기준으로 중복 제거하고 `k=60` RRF 점수로 내림차순 정렬합니다.
    ///
    /// - 목적: 여러 쿼리에서 상위권에 반복 노출된 공고가 단일 쿼리 1위 공고보다 높은 앙상블 점수를 얻도록 집계합니다.
    /// - 입력/인자:
    ///   - `&self` - `RankingService` 참조
    ///   - `query_results` - 검색어별 노출 순위(1-based) 원시 공고 묶음 슬라이스
    ///   - `trace_id` - 분산 추적 식별자(공백 또는 빈 문자열이면 UUID v4 자동 발급)
    /// - 반환값: RRF 점수 내림차순으로 정렬된 `Vec<RankedJobCandidate>` (입력이 비어 있으면 빈 벡터)
    /// - 에러: RRF 기여도 또는 누적 점수가 `NaN`/`Infinite`/`<= 0`인 경우 `RANK_ERROR_CALCULATION` 반환
    #[allow(clippy::result_large_err)]
    #[tracing::instrument(skip(self), ret, err)]
    pub fn rank_candidates(
        &self,
        query_results: &[QueryCrawlResult],
        trace_id: &str,
    ) -> Result<Vec<RankedJobCandidate>, AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        // 모든 쿼리 결과가 비어 있는 경우 Warning 로그만 남기고 정상 빈 벡터를 반환합니다.
        if query_results.is_empty() || query_results.iter().all(|qr| qr.items.is_empty()) {
            let warn_code = build_error_code(AppDomain::Rank, UxTag::Warn, "EMPTY_INPUT");
            tracing::warn!(
                code = %warn_code,
                trace_id = %resolved_trace_id,
                "랭킹 대상 공고 입력이 비어 있어 RRF 랭킹을 건너뜁니다."
            );
            return Ok(Vec::new());
        }

        // `(platform, external_id)` 복합 키를 기준으로 여러 쿼리에 흩어진 동일 공고를 단일 후보로 병합합니다.
        let mut candidate_map: HashMap<(String, String), RankedJobCandidate> = HashMap::new();

        for qr in query_results {
            // 동일 쿼리 응답 내에 중복된 공고가 섞여 있어도 최상위(최초) 1회 순위만 반영합니다.
            let mut seen_in_query: HashSet<(String, String)> = HashSet::new();

            for (idx, item) in qr.items.iter().enumerate() {
                // RRF 공식은 0-based가 아닌 1-based 순위(`rank >= 1`)를 사용합니다.
                let rank = idx + 1;
                let key = (item.platform.clone(), item.external_id.clone());

                if !seen_in_query.insert(key.clone()) {
                    continue;
                }

                // RRF 기여도 산식: 1 / (k + rank) (k = 60.0)
                let contrib = 1.0_f64 / (RRF_K + rank as f64);
                if !contrib.is_finite() {
                    return Err(AppError::Structured(AppErrorResponse::new(
                        AppDomain::Rank,
                        UxTag::Error,
                        "CALCULATION",
                        format!(
                            "RRF 기여도 계산 중 비정상 수치가 발생했습니다(platform={}, external_id={}, rank={rank}).",
                            item.platform, item.external_id
                        ),
                        &resolved_trace_id,
                    )));
                }

                let entry = candidate_map.entry(key).or_insert_with(|| RankedJobCandidate {
                    item: item.clone(),
                    rrf_score: 0.0,
                    query_ranks: HashMap::new(),
                });
                entry.rrf_score += contrib;
                entry.query_ranks.insert(qr.query.clone(), rank);
            }
        }

        let mut candidates: Vec<RankedJobCandidate> = candidate_map.into_values().collect();

        // 누적된 모든 후보의 `rrf_score`가 유한한 양수인지 최종 검증합니다.
        for candidate in &candidates {
            if !candidate.rrf_score.is_finite() || candidate.rrf_score <= 0.0 {
                return Err(AppError::Structured(AppErrorResponse::new(
                    AppDomain::Rank,
                    UxTag::Error,
                    "CALCULATION",
                    format!(
                        "공고({}, {})의 누적 RRF 점수가 유효하지 않습니다: {}",
                        candidate.item.platform, candidate.item.external_id, candidate.rrf_score
                    ),
                    &resolved_trace_id,
                )));
            }
        }

        // RRF 점수 내림차순 정렬 후 동점 시 교차 노출 쿼리 수 내림차순, 플랫폼·공고ID 오름차순으로 결정적 정렬합니다.
        candidates.sort_by(|a, b| {
            b.rrf_score
                .total_cmp(&a.rrf_score)
                .then_with(|| b.query_ranks.len().cmp(&a.query_ranks.len()))
                .then_with(|| a.item.platform.cmp(&b.item.platform))
                .then_with(|| a.item.external_id.cmp(&b.item.external_id))
        });

        Ok(candidates)
    }

    /// 상세 정보가 보강된 공고 목록에 대해 RRF 정규화(70점), 재택 가산(15점), 기술 스택 일치(15점) 기반 `match_score`(0~100)를 계산합니다.
    ///
    /// - 목적: 각 공고의 `rrf_score`, `is_remote`, `tech_tags`와 사용자 프로필 `tech_tags`를 결합해 직관적인 0~100점 매칭 점수를 채웁니다.
    /// - 입력/인자:
    ///   - `&self` - `RankingService` 참조
    ///   - `jobs` - `match_score`를 제자리(in-place) 갱신할 `JobPosting` 가변 슬라이스
    ///   - `profile_tech_tags` - 사용자 직무 프로필의 보유/선호 기술 스택 문자열 슬라이스
    ///   - `trace_id` - 분산 추적 식별자(공백 또는 빈 문자열이면 UUID v4 자동 발급)
    /// - 반환값: 정상 산출 완료 시 `Ok(())` (빈 슬라이스는 Warning 로그 후 `Ok(())`)
    /// - 에러: 입력 `rrf_score`가 `NaN`/`Infinite`/음수이거나 중간 계산값이 비정상인 경우 `RANK_ERROR_CALCULATION` 반환
    #[allow(clippy::result_large_err)]
    #[tracing::instrument(skip(self), ret, err)]
    pub fn calculate_match_scores(
        &self,
        jobs: &mut [JobPosting],
        profile_tech_tags: &[String],
        trace_id: &str,
    ) -> Result<(), AppError> {
        let resolved_trace_id = trace_util::normalize_or_generate_trace_id(trace_id);
        tracing::Span::current().record("trace_id", resolved_trace_id.as_str());

        if jobs.is_empty() {
            let warn_code = build_error_code(AppDomain::Rank, UxTag::Warn, "EMPTY_INPUT");
            tracing::warn!(
                code = %warn_code,
                trace_id = %resolved_trace_id,
                "매칭 점수를 산출할 공고 목록이 비어 있습니다."
            );
            return Ok(());
        }

        // 모든 공고의 RRF 점수가 유한하며 0 이상인지 먼저 검증해 NaN/Infinite/음수 전파를 차단합니다.
        for job in jobs.iter() {
            if !job.rrf_score.is_finite() || job.rrf_score < 0.0 {
                return Err(AppError::Structured(AppErrorResponse::new(
                    AppDomain::Rank,
                    UxTag::Error,
                    "CALCULATION",
                    format!(
                        "매칭 점수 계산 중 비정상 RRF 점수(NaN/Infinite/음수)가 감지되었습니다(platform={}, external_id={}, rrf_score={}).",
                        job.platform, job.external_id, job.rrf_score
                    ),
                    &resolved_trace_id,
                )));
            }
        }

        // 현재 배치 내 최고 RRF 점수를 기준으로 0~70점 구간 상대 스케일링을 수행합니다.
        let max_rrf = jobs.iter().map(|job| job.rrf_score).fold(0.0_f64, f64::max);

        // 대소문자·공백·별칭(`.js`, `Spring Boot`↔`Spring`, `K8s`↔`Kubernetes` 등)을 표준 키로 정규화합니다.
        let profile_tags_set: HashSet<String> = profile_tech_tags
            .iter()
            .map(|tag| canonicalize_tech_tag(tag))
            .filter(|tag| !tag.is_empty())
            .collect();

        for job in jobs.iter_mut() {
            // 1) RRF 정규화 점수 (최대 70.0점, max_rrf == 0.0이면 0으로 나눗셈 없이 0.0점 부여)
            let rrf_points = if max_rrf > 0.0 {
                (job.rrf_score / max_rrf) * MAX_RRF_SCORE_POINTS
            } else {
                0.0
            };
            if !rrf_points.is_finite() {
                return Err(AppError::Structured(AppErrorResponse::new(
                    AppDomain::Rank,
                    UxTag::Error,
                    "CALCULATION",
                    format!(
                        "공고({}, {})의 RRF 정규화 점수 계산이 유효하지 않습니다.",
                        job.platform, job.external_id
                    ),
                    &resolved_trace_id,
                )));
            }

            // 2) 근무 형태 가산점 (풀재택 2 -> +15, 하이브리드 1 -> +8, 일반 출근 0 -> +0)
            let remote_bonus = match job.is_remote {
                2 => 15.0_f64,
                1 => 8.0_f64,
                _ => 0.0_f64,
            };

            // 3) 기술 스택 일치 가산점 (별칭 정규화 기준 중복 제거 교집합당 +5점, 최대 3개 = +15점)
            let job_tags_set: HashSet<String> = job
                .tech_tags
                .iter()
                .map(|tag| canonicalize_tech_tag(tag))
                .filter(|tag| !tag.is_empty())
                .collect();
            let overlap_count = job_tags_set.intersection(&profile_tags_set).count();
            let tech_bonus = ((overlap_count.min(3)) * 5) as f64;

            // 4) 총합 유한성 검증 후 반올림 및 0..=100 정수 클램핑 적용
            let total = rrf_points + remote_bonus + tech_bonus;
            if !total.is_finite() {
                return Err(AppError::Structured(AppErrorResponse::new(
                    AppDomain::Rank,
                    UxTag::Error,
                    "CALCULATION",
                    format!(
                        "공고({}, {})의 최종 매칭 점수 합산이 유효하지 않습니다.",
                        job.platform, job.external_id
                    ),
                    &resolved_trace_id,
                )));
            }

            job.match_score = total.round().clamp(0.0, 100.0) as i32;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::EnvFilter;

    use super::*;
    use crate::crawlers::RawJobItem;
    use crate::models::JobStatus;
    use crate::utils::trace_util::{JobPilotLogFormatter, TraceIdLayer};

    /// 테스트용 `RawJobItem` 더미를 간결하게 생성합니다.
    ///
    /// - 목적: RRF 랭킹 단위 테스트에서 플랫폼, 고유 ID, 제목만 지정해 원시 공고를 생성합니다.
    /// - 입력/인자: `platform` - 플랫폼명, `external_id` - 공고 고유 ID, `title` - 공고 제목
    /// - 반환값: 생성된 `RawJobItem`
    /// - 에러: 없음
    fn make_raw_item(platform: &str, external_id: &str, title: &str) -> RawJobItem {
        RawJobItem {
            platform: platform.to_string(),
            external_id: external_id.to_string(),
            company_name: "테스트주식회사".to_string(),
            title: title.to_string(),
            detail_url: format!("https://example.com/{platform}/{external_id}"),
            deadline: Some("2026-12-31".to_string()),
            applicants_count: 5,
            location: Some("서울".to_string()),
        }
    }

    /// 테스트용 `JobPosting` 더미를 간결하게 생성합니다.
    ///
    /// - 목적: `calculate_match_scores` 테스트에서 RRF 점수, 원격 여부, 기술 태그를 지정해 공고 엔티티를 구성합니다.
    /// - 입력/인자: `platform` - 플랫폼명, `external_id` - 공고 ID, `rrf_score` - RRF 점수, `is_remote` - 재택 코드, `tech_tags` - 기술 태그 목록
    /// - 반환값: 초기화된 `JobPosting`
    /// - 에러: 없음
    fn make_job_posting(
        platform: &str,
        external_id: &str,
        rrf_score: f64,
        is_remote: i32,
        tech_tags: Vec<&str>,
    ) -> JobPosting {
        JobPosting {
            id: None,
            platform: platform.to_string(),
            external_id: external_id.to_string(),
            profile_id: Some(1),
            company_name: "테스트기업".to_string(),
            title: format!("테스트 공고 {external_id}"),
            detail_url: format!("https://example.com/{platform}/{external_id}"),
            deadline: None,
            applicants_count: 0,
            is_remote,
            location: Some("서울".to_string()),
            tech_tags: tech_tags.into_iter().map(str::to_string).collect(),
            rrf_score,
            match_score: 0,
            status: JobStatus::NEW,
            applied_at: None,
            created_at: None,
            updated_at: None,
        }
    }

    /// 테스트 중 `tracing` Warning 로그 출력을 메모리 버퍼로 수집하기 위한 공유 라이터.
    #[derive(Clone)]
    struct TestLogWriter(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for TestLogWriter {
        /// 로그 바이트를 내부 버퍼에 기록합니다.
        ///
        /// - 목적: 테스트에서 `RANK_WARN_EMPTY_INPUT` 등의 로그 코드 출력을 검증합니다.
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
        /// - 목적: `std::io::Write` 트레이트 구현을 완성합니다.
        /// - 입력/인자: 없음
        /// - 반환값: 항상 `Ok(())`
        /// - 에러: 없음
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// [시나리오 2] 3개 쿼리 중 2개 이상에서 상위(1~3위)에 동시 노출된 공고가 단일 쿼리 1위(`1/61`) 공고보다 높은 RRF 점수를 획득하고 1-based 순위가 정확히 기록되는지 검증합니다.
    ///
    /// - 목적: `k=60` 1-based RRF 공식, 동일 쿼리 내 중복 1회 제한, 결정적 타이브레이커 정렬을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 검증 단언 실패 시 패닉
    #[test]
    fn test_scenario2_rrf_ensemble_multi_query_beats_single_top_rank() {
        let service = RankingService::new();

        // 쿼리 1 ("Rust"): C(1위), B(2위), A(3위)
        // 쿼리 2 ("백엔드"): B(1위), A(2위), D(3위)
        // 쿼리 3 ("시스템"): A(1위), D(2위), B(3위) + 동일 쿼리 내 A 중복 등장(무시되어야 함)
        let item_a_1 = make_raw_item("SARAMIN", "job-A", "Rust 백엔드 개발자");
        let item_a_dup = make_raw_item("SARAMIN", "job-A", "Rust 백엔드 개발자(중복)");
        let item_b = make_raw_item("JOBKOREA", "job-B", "시스템 Rust 백엔드");
        let item_c = make_raw_item("INCRUIT", "job-C", "단일쿼리 1위 공고");
        let item_d = make_raw_item("SARAMIN", "job-D", "백엔드 엔지니어");

        let query_results = vec![
            QueryCrawlResult {
                query: "Rust".to_string(),
                items: vec![item_c.clone(), item_b.clone(), item_a_1.clone()],
            },
            QueryCrawlResult {
                query: "백엔드".to_string(),
                items: vec![item_b.clone(), item_a_1.clone(), item_d.clone()],
            },
            QueryCrawlResult {
                query: "시스템".to_string(),
                items: vec![
                    item_a_1.clone(),
                    item_d.clone(),
                    item_b.clone(),
                    item_a_dup,
                ],
            },
        ];

        let ranked = service
            .rank_candidates(&query_results, "trace-scenario-2")
            .expect("RRF 랭킹 계산이 성공해야 합니다");

        assert_eq!(ranked.len(), 4);

        // 기대 RRF 점수 계산 (k=60, 1-based rank):
        // A: 1/63 + 1/62 + 1/61 (중복 4위는 합산 제외)
        // B: 1/62 + 1/61 + 1/63 (A와 동일 RRF 점수, 교차 쿼리 3개 -> platform 오름차순으로 JOBKOREA(B) < SARAMIN(A))
        // D: 1/63 + 1/62 (2개 쿼리 노출 -> 단일 1위 C보다 높음)
        // C: 1/61 (단일 쿼리 1위)
        let expected_ab = (1.0 / 61.0) + (1.0 / 62.0) + (1.0 / 63.0);
        let expected_d = (1.0 / 63.0) + (1.0 / 62.0);
        let expected_c = 1.0 / 61.0;

        assert_eq!(ranked[0].item.external_id, "job-B");
        assert_eq!(ranked[1].item.external_id, "job-A");
        assert_eq!(ranked[2].item.external_id, "job-D");
        assert_eq!(ranked[3].item.external_id, "job-C");

        assert!((ranked[0].rrf_score - expected_ab).abs() < 1e-12);
        assert!((ranked[1].rrf_score - expected_ab).abs() < 1e-12);
        assert!((ranked[2].rrf_score - expected_d).abs() < 1e-12);
        assert!((ranked[3].rrf_score - expected_c).abs() < 1e-12);

        // 2개 이상 쿼리 상위권(D: 2개 쿼리 2·3위)이 단일 쿼리 1위(C: 1/61)보다 확실히 우위인지 검증합니다.
        assert!(ranked[2].rrf_score > ranked[3].rrf_score);

        // A의 query_ranks는 1-based 순위이며, 동일 쿼리("시스템") 중복 등장은 최초 순위(1)만 유지해야 합니다.
        assert_eq!(ranked[1].query_ranks.get("Rust"), Some(&3));
        assert_eq!(ranked[1].query_ranks.get("백엔드"), Some(&2));
        assert_eq!(ranked[1].query_ranks.get("시스템"), Some(&1));
        assert_eq!(ranked[1].query_ranks.len(), 3);

        // C의 query_ranks는 단일 쿼리 1위만 포함해야 합니다.
        assert_eq!(ranked[3].query_ranks.get("Rust"), Some(&1));
        assert_eq!(ranked[3].query_ranks.len(), 1);
    }

    /// [시나리오 3] `is_remote` 가산점(+15/+8/+0), 대소문자 무관 중복 제거 기술 스택 가산점(+5/개, 최대 +15), RRF 정규화(최대 70)가 `0..=100` 정수로 정확히 산출되는지 검증합니다.
    ///
    /// - 목적: `calculate_match_scores`의 가중치 분배, 중복 태그 방어, 반올림 및 클램핑을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 검증 단언 실패 시 패닉
    #[test]
    fn test_scenario3_calculate_match_scores_weights_dedup_and_bounds() {
        let service = RankingService::new();
        let profile_tags = vec![
            "Rust".to_string(),
            "PostgreSQL".to_string(),
            "Docker".to_string(),
            "Tauri".to_string(),
        ];

        let max_rrf = 0.04;
        let mut jobs = vec![
            // 1) 최고 RRF(70) + 풀재택(15) + 중복 포함 4종 일치(최대 15점 상한) = 100점
            make_job_posting(
                "SARAMIN",
                "perfect",
                max_rrf,
                2,
                vec!["rust", "RUST", "postgresql", "docker", "tauri"],
            ),
            // 2) 절반 RRF(35) + 하이브리드(8) + 2종 일치(10) = 53점
            make_job_posting(
                "JOBKOREA",
                "hybrid",
                max_rrf * 0.5,
                1,
                vec!["Rust", "  docker ", "Docker", "Kubernetes"],
            ),
            // 3) 0.25 RRF(17.5) + 일반출근(0) + 1종 일치(5) = 22.5 -> 반올림 23점
            make_job_posting(
                "INCRUIT",
                "onsite",
                max_rrf * 0.25,
                0,
                vec!["POSTGRESQL", "Java"],
            ),
            // 4) RRF 0.0(0) + 알 수 없는 is_remote(0) + 미일치(0) = 0점
            make_job_posting("SARAMIN", "zero", 0.0, 99, vec!["Python"]),
        ];

        service
            .calculate_match_scores(&mut jobs, &profile_tags, "trace-scenario-3")
            .expect("매칭 점수 계산이 성공해야 합니다");

        assert_eq!(jobs[0].match_score, 100);
        assert_eq!(jobs[1].match_score, 53);
        assert_eq!(jobs[2].match_score, 23);
        assert_eq!(jobs[3].match_score, 0);

        for job in &jobs {
            assert!((0..=100).contains(&job.match_score));
        }
    }

    /// [경계] 빈 입력(`RANK_WARN_EMPTY_INPUT`), `NaN`/`Infinite`/음수(`RANK_ERROR_CALCULATION`), `max_rrf == 0.0` 경계 케이스를 검증합니다.
    ///
    /// - 목적: 비정상 수치 입력 시 패닉 대신 규격화된 `AppError`를 반환하고, 빈 입력 시 Warning 로그 후 정상 반환함을 확인합니다.
    /// - 입력/인자: 없음
    /// - 반환값: 없음 (`()` 반환)
    /// - 에러: 검증 단언 실패 시 패닉
    #[test]
    fn test_boundary_empty_inputs_nan_infinite_negative_and_zero_max_rrf() {
        let _tracing_guard = trace_util::lock_tracing_for_test();
        let buffer = Arc::new(Mutex::new(Vec::new()));
        let writer = TestLogWriter(Arc::clone(&buffer));

        let subscriber = tracing_subscriber::registry()
            .with(EnvFilter::new("info"))
            .with(TraceIdLayer)
            .with(
                tracing_subscriber::fmt::layer()
                    .with_ansi(false)
                    .with_writer(move || writer.clone())
                    .event_format(JobPilotLogFormatter),
            );

        let service = RankingService::new();

        tracing::subscriber::with_default(subscriber, || {
            // 1) 빈 쿼리 목록 -> RANK_WARN_EMPTY_INPUT 로그 + Ok(vec![])
            let empty_ranked = service
                .rank_candidates(&[], "trace-empty-1")
                .expect("빈 입력 RRF 랭킹은 Ok(Vec::new())여야 합니다");
            assert!(empty_ranked.is_empty());

            // 2) 모든 쿼리의 items가 비어 있는 경우 -> RANK_WARN_EMPTY_INPUT 로그 + Ok(vec![])
            let all_empty_items = vec![QueryCrawlResult {
                query: "Rust".to_string(),
                items: Vec::new(),
            }];
            let empty_items_ranked = service
                .rank_candidates(&all_empty_items, "trace-empty-2")
                .expect("항목이 없는 쿼리 목록도 Ok(Vec::new())여야 합니다");
            assert!(empty_items_ranked.is_empty());

            // 3) calculate_match_scores에 빈 공고 슬라이스 전달 -> RANK_WARN_EMPTY_INPUT 로그 + Ok(())
            let mut empty_jobs: Vec<JobPosting> = Vec::new();
            service
                .calculate_match_scores(&mut empty_jobs, &["Rust".to_string()], "trace-empty-3")
                .expect("빈 공고 목록 매칭 점수 계산은 Ok(())여야 합니다");
        });

        let log_output = String::from_utf8(buffer.lock().expect("로그 버퍼 잠금 실패").clone())
            .expect("로그는 유효한 UTF-8이어야 합니다");
        assert!(
            log_output.contains("RANK_WARN_EMPTY_INPUT"),
            "빈 입력 시 RANK_WARN_EMPTY_INPUT 경고가 기록되어야 합니다: {log_output}"
        );
        assert!(log_output.contains("trace-empty-1"));
        assert!(log_output.contains("trace-empty-2"));
        assert!(log_output.contains("trace-empty-3"));

        // 4) NaN / Infinity / NegInfinity / 음수 rrf_score 방어 검증 -> RANK_ERROR_CALCULATION
        for bad_score in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.01] {
            let mut bad_jobs = vec![make_job_posting("SARAMIN", "bad", bad_score, 2, vec!["Rust"])];
            let err = service
                .calculate_match_scores(&mut bad_jobs, &["Rust".to_string()], "   ")
                .expect_err("비정상 RRF 점수는 에러를 반환해야 합니다");
            let resp = err.to_response();
            assert_eq!(resp.code, "RANK_ERROR_CALCULATION");
            // 공백 trace_id 전달 시에도 유효한 36자리 UUID v4가 자동 발급되어야 합니다.
            assert_eq!(resp.trace_id.len(), 36);
        }

        // 5) 모든 공고의 rrf_score == 0.0 (`max_rrf == 0.0`)인 경우 0 나눗셈 없이 가산점만 반영되어야 합니다.
        let mut zero_rrf_jobs = vec![make_job_posting(
            "JOBKOREA",
            "zero-rrf",
            0.0,
            2,
            vec!["Rust", "Tauri"],
        )];
        service
            .calculate_match_scores(
                &mut zero_rrf_jobs,
                &["Rust".to_string(), "Tauri".to_string()],
                "trace-zero-max",
            )
            .expect("max_rrf == 0.0인 경우에도 패닉이나 NaN 없이 계산되어야 합니다");
        assert_eq!(zero_rrf_jobs[0].match_score, 25); // 0(RRF) + 15(재택) + 10(기술 2개)
    }
}
