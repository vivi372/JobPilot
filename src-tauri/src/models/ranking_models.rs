//! 다중 검색어 1차 필터링, RRF 앙상블 랭킹 및 크롤링 오케스트레이션 결과 전송 객체(DTO) 모듈.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::crawlers::RawJobItem;

/// 쿼리별 수집 결과 묶음 (다중 검색어 RRF 랭킹 입력용 DTO).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(dead_code)] // Task 06·08 및 binary crate(main.rs) 미호출 경로 clippy -D warnings 허용
pub struct QueryCrawlResult {
    /// 검색에 사용된 단일 키워드 문자열.
    pub query: String,
    /// 해당 검색어에서 노출 순위(1-based)대로 수집된 원시 공고 목록.
    pub items: Vec<RawJobItem>,
}

/// 1차 하드 룰 필터를 통과하고 RRF 앙상블 점수가 산출된 공고 후보 DTO.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[allow(dead_code)] // Task 06·08 및 binary crate(main.rs) 미호출 경로 clippy -D warnings 허용
pub struct RankedJobCandidate {
    /// 대표 원시 공고 데이터.
    pub item: RawJobItem,
    /// 다중 검색어 RRF 공식(k=60)으로 누적 산출된 앙상블 점수.
    pub rrf_score: f64,
    /// 검색 키워드별 노출 순위 맵 (key: query, value: 1-based rank).
    pub query_ranks: HashMap<String, usize>,
}

/// 공고 수집, 필터링, RRF 랭킹 및 DB Upsert 실행 최종 결과 요약 DTO.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(dead_code)] // Task 08 Tauri IPC 커맨드 연결 전 binary crate(main.rs) clippy -D warnings 허용
pub struct CrawlAndRankSummary {
    /// 크롤링된 총 원시 공고 수 (다중 쿼리 합계, 중복 포함).
    pub total_fetched: usize,
    /// 1차 하드 룰 컷으로 배제된 공고 수.
    pub filtered_count: usize,
    /// RRF 점수가 매겨진 중복 제거 유효 공고 수.
    pub ranked_count: usize,
    /// Lazy Detail 크롤링을 수행한 상위 공고 수.
    pub detail_scraped: usize,
    /// SQLite에 신규 삽입된 공고 건수.
    pub inserted_count: usize,
    /// 기존 공고 중 갱신된 건수 (`status != 'APPLIED'` 대상만 포함).
    pub updated_count: usize,
}
