/**
 * 공고 목록 필터링에 사용하는 채용 플랫폼 구분 타입 (`ALL` 포함).
 */
export type PlatformType = "ALL" | "SARAMIN" | "JOBKOREA" | "INCRUIT";

/**
 * 개별 채용 공고가 소속된 원본 채용 플랫폼 식별자 타입.
 */
export type JobPlatform = "SARAMIN" | "JOBKOREA" | "INCRUIT";

/**
 * 개별 채용 공고의 현재 열람 및 지원 진행 상태 타입.
 */
export type JobStatusValue = "NEW" | "VIEWED" | "APPLIED" | "PASS";

/**
 * 사용자가 프론트엔드에서 직접 수동 전이할 수 있는 공고 상태 타입.
 */
export type UpdatableJobStatus = "PASS" | "NEW" | "VIEWED";

/**
 * 공고 목록 필터링에 사용하는 지원 상태 구분 타입 (`ALL` 포함).
 */
export type JobStatusType = "ALL" | "NEW" | "VIEWED" | "APPLIED" | "PASS";

/**
 * 공고 목록 조회 시 백엔드에 전달하는 정렬 기준 열거형 타입.
 * - `RRF_DESC`: RRF 앙상블 점수 높은 순 (기본값)
 * - `MATCH_SCORE_DESC`: 기술 스택 매칭 점수 높은 순
 * - `CREATED_AT_DESC`: 최신 수집순
 * - `DEADLINE_ASC`: 접수 마감일 임박 순
 */
export type JobSortOrder =
  | "RRF_DESC"
  | "MATCH_SCORE_DESC"
  | "CREATED_AT_DESC"
  | "DEADLINE_ASC";

/**
 * 백엔드 `JobPosting` / 공고 카드 DTO와 1:1로 매핑되는 채용 공고 엔티티 인터페이스.
 */
export interface JobPostingCard {
  /** SQLite `job_postings` 테이블의 고유 기본 키 */
  id: number;
  /** 공고가 수집된 출처 채용 플랫폼 */
  platform: JobPlatform;
  /** 채용 플랫폼 내부의 고유 공고 식별자 */
  external_id: string;
  /** 공고가 매칭된 직무 프로필 외래 키 (미지정 또는 삭제 시 null) */
  profile_id?: number | null;
  /** 채용을 진행하는 기업명 */
  company_name: string;
  /** 채용 공고 제목 */
  title: string;
  /** 채용 공고 상세 페이지 원본 URL */
  detail_url: string;
  /** 접수 마감일 문자열 (상시채용 등 미상 시 null) */
  deadline: string | null;
  /** 현재 집계된 지원자 수 */
  applicants_count: number;
  /** 원격근무 유형 코드 (`0`: 일반출근, `1`: 하이브리드, `2`: 풀재택) */
  is_remote: number;
  /** 근무 지역 정보 문자열 (정보 없을 시 null) */
  location: string | null;
  /** 공고에서 추출된 핵심 기술 스택 태그 목록 */
  tech_tags: string[];
  /** 다중 검색어 RRF(Reciprocal Rank Fusion) 앙상블 점수 */
  rrf_score: number;
  /** 직무 프로필 기반 기술 매칭 점수 (`0` ~ `100`) */
  match_score: number;
  /** 현재 공고의 열람 및 지원 상태 */
  status: JobStatusValue;
  /** 입사지원 완료 시각 문자열 (미지원 시 null) */
  applied_at?: string | null;
  /** DB 레코드 최초 생성 시각 문자열 */
  created_at?: string | null;
  /** DB 레코드 마지막 수정 시각 문자열 */
  updated_at?: string | null;
}

/**
 * `get_job_postings` IPC 커맨드 호출 시 전달하는 조회 파라미터 인터페이스.
 */
export interface GetJobPostingsParams {
  /** 조회 대상 직무 프로필 ID */
  profile_id: number;
  /** 필터링할 채용 플랫폼 구분 */
  platform: PlatformType;
  /** 필터링할 공고 지원 상태 구분 */
  status: JobStatusType;
  /** 공고 목록 정렬 기준 */
  order_by: JobSortOrder;
}

/**
 * `crawl_jobs` IPC 커맨드 호출 시 전달하는 수집 요청 파라미터 인터페이스.
 */
export interface CrawlJobsParams {
  /** 크롤링 및 RRF 랭킹을 실행할 직무 프로필 ID */
  profile_id: number;
}

import type { WebviewBounds } from "./settings";

/**
 * `open_job_webview` IPC 커맨드 호출 시 전달하는 인앱 웹뷰 공고 열기 파라미터 인터페이스.
 */
export interface OpenJobWebviewParams {
  /** 인앱 웹뷰로 열고 상태를 갱신할 공고 ID */
  job_id: number;
  /** 열람할 공고 상세 URL */
  url: string;
  /** 자동 선택할 매핑 이력서 제목 (선택) */
  resume_title?: string | null;
  /** 우측 60% 스플릿 영역 임베디드 좌표/크기 */
  bounds: WebviewBounds;
}

/**
 * `open_job_for_apply` IPC 커맨드 호출 시 전달하는 활성 공고 등록 파라미터 인터페이스.
 */
export interface OpenJobForApplyParams {
  /** 브라우저로 열고 활성 지원 세션에 등록할 공고 ID */
  job_id: number;
}

/**
 * `update_job_status` IPC 커맨드 호출 시 전달하는 공고 상태 변경 파라미터 인터페이스.
 */
export interface UpdateJobStatusParams {
  /** 상태를 변경할 공고 ID */
  job_id: number;
  /** 변경 목표 상태 (`PASS`, `NEW`, `VIEWED` 중 하나) */
  status: UpdatableJobStatus;
}

/**
 * `crawl_jobs` 실행 완료 후 백엔드(`CrawlAndRankSummary`)가 반환하는 수집·랭킹 요약 인터페이스.
 */
export interface CrawlAndRankSummary {
  /** 다중 검색어 크롤링으로 수집된 총 원시 공고 수 (중복 포함) */
  total_fetched: number;
  /** 1차 하드 룰 필터링에 의해 제외된 공고 수 */
  filtered_count: number;
  /** RRF 앙상블 점수가 산출된 중복 제거 유효 공고 수 */
  ranked_count: number;
  /** 상세 페이지 Lazy Detail 스크래핑을 수행한 상위 공고 수 */
  detail_scraped: number;
  /** SQLite에 신규 삽입된 공고 건수 */
  inserted_count: number;
  /** 기존 공고 중 최신 정보로 갱신된 건수 (`APPLIED` 제외) */
  updated_count: number;
}

/**
 * 인앱 웹뷰에서 사용자가 최종 제출 버튼을 직접 클릭했을 때 방출되는 `app://job-applied` 이벤트 페이로드.
 */
export interface JobAppliedPayload {
  /** 지원 완료 처리된 채용 공고 ID */
  jobId: number;
}

/**
 * 브라우저 확장/로컬 Axum API 완료 신호 수신 시 백엔드가 방출하는 `job-status-changed` 이벤트 페이로드.
 */
export interface JobStatusChangedPayload {
  /** 지원 완료 처리된 채용 공고 ID */
  job_id: number;
  /** 변경된 최종 공고 상태 (`'APPLIED'`) */
  new_status: "APPLIED";
}

/**
 * 공고 관리 Zustand 스토어(`useJobStore`)의 상태 필드 인터페이스.
 */
export interface JobStoreState {
  /** 현재 화면에 표시할 조회된 공고 목록 */
  jobs: JobPostingCard[];
  /** 현재 선택된 채용 플랫폼 필터 */
  selectedPlatform: PlatformType;
  /** 현재 선택된 공고 상태 필터 */
  selectedStatus: JobStatusType;
  /** 현재 선택된 공고 정렬 기준 */
  selectedSort: JobSortOrder;
  /** 사용자가 지원을 위해 브라우저로 연 현재 활성 공고 ID (없으면 null) */
  activeJobId: number | null;
  /** 공고 조회 또는 크롤링 진행 중 여부 */
  isLoading: boolean;
  /** 최근 공고 IPC 통신 중 발생한 오류 메시지 (정상 시 null) */
  error: string | null;
}

/**
 * 공고 관리 Zustand 스토어(`useJobStore`)의 액션 메서드 인터페이스.
 */
export interface JobStoreActions {
  /** 지정된 프로필 ID와 현재 필터/정렬 조건으로 공고 목록을 비동기 조회한다. */
  fetchJobs: (profileId: number) => Promise<void>;
  /** 지정된 프로필 기준으로 3사 크롤링 및 RRF 랭킹 파이프라인을 실행한다. */
  crawlJobs: (profileId: number) => Promise<CrawlAndRankSummary>;
  /** 공고를 지원 검토용 활성 세션으로 등록하고 인앱 스플릿 웹뷰 실행을 요청한다. */
  openJobForApply: (jobId: number, bounds?: WebviewBounds) => Promise<void>;
  /** 공고의 진행 상태를 수동으로 변경하고 인메모리 목록을 불변 갱신한다. */
  updateJobStatus: (jobId: number, status: UpdatableJobStatus) => Promise<void>;
  /** `job-status-changed` 이벤트 수신 시 인메모리 공고 상태를 `'APPLIED'`로 불변 갱신한다. */
  onJobStatusChanged: (jobId: number, newStatus: "APPLIED") => void;
  /** 채용 플랫폼 필터 상태를 변경한다. */
  setPlatformFilter: (platform: PlatformType) => void;
  /** 공고 상태 필터 상태를 변경한다. */
  setStatusFilter: (status: JobStatusType) => void;
  /** 공고 목록 정렬 기준을 변경한다. */
  setSortOrder: (order: JobSortOrder) => void;
}

/**
 * 공고 관리 Zustand 스토어의 전체 상태 및 액션 결합 타입.
 */
export type JobStore = JobStoreState & JobStoreActions;

/**
 * `useJobPostings` 커스텀 훅이 컴포넌트에 노출하는 반환 객체 인터페이스.
 */
export interface UseJobPostingsResult {
  /** 현재 조회된 공고 목록 */
  jobs: JobPostingCard[];
  /** 현재 적용된 채용 플랫폼 필터 */
  selectedPlatform: PlatformType;
  /** 현재 적용된 공고 상태 필터 */
  selectedStatus: JobStatusType;
  /** 현재 적용된 공고 정렬 기준 */
  selectedSort: JobSortOrder;
  /** 현재 지원 검토 중인 활성 공고 ID */
  activeJobId: number | null;
  /** 공고 목록 조회 또는 크롤링 진행 중 여부 */
  isLoading: boolean;
  /** 최근 공고 관련 IPC 오류 메시지 */
  error: string | null;
  /** 현재 공고 조회의 기준이 되는 활성 직무 프로필 ID */
  activeProfileId: number | null;
  /** 현재 활성 프로필 및 필터 기준으로 공고 목록을 수동 재조회하는 함수 */
  refreshJobs: () => Promise<void>;
  /** 현재 활성 프로필 기준으로 공고 수집을 실행한 뒤 목록을 갱신하는 함수 */
  triggerCrawl: () => Promise<CrawlAndRankSummary | null>;
  /** 특정 공고의 지원용 인앱 스플릿 웹뷰 열기 및 활성 세션 등록을 수행하는 함수 */
  openJobForApply: (jobId: number, bounds?: WebviewBounds) => Promise<void>;
  /** 특정 공고의 지원 상태를 변경하는 함수 */
  updateJobStatus: (jobId: number, status: UpdatableJobStatus) => Promise<void>;
  /** 채용 플랫폼 필터를 변경하는 함수 */
  setPlatformFilter: (platform: PlatformType) => void;
  /** 공고 상태 필터를 변경하는 함수 */
  setStatusFilter: (status: JobStatusType) => void;
  /** 공고 정렬 기준을 변경하는 함수 */
  setSortOrder: (order: JobSortOrder) => void;
}
