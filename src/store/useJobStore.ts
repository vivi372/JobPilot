import { create } from "zustand";
import { extractErrorMessage, loggedInvoke } from "../services/tauri-client";
import type {
  CrawlAndRankSummary,
  CrawlJobsParams,
  GetJobPostingsParams,
  JobPostingCard,
  JobSortOrder,
  JobStatusType,
  JobStore,
  OpenJobWebviewParams,
  PlatformType,
  UpdatableJobStatus,
  UpdateJobStatusParams,
  WebviewBounds,
} from "../types";

/**
 * 공고 목록 조회(`fetchJobs`)의 동시·연속 호출 시 최신 요청만 반영하기 위한 단조 증가 시퀀스 카운터.
 */
let latestFetchSeq = 0;

/**
 * 채용 공고 목록, 필터/정렬 조건, 지원 진행 상태 및 활성 공고를 관리하는 Zustand 전역 스토어.
 *
 * - 목적: `useJobPostings` 훅과 UI 계층이 공유하는 공고 도메인 상태 및 Tauri IPC 액션을 캡슐화한다.
 * - 통신 규칙: 모든 백엔드 IPC 호출은 `loggedInvoke` 인터셉터를 경유한다.
 */
export const useJobStore = create<JobStore>()((set, get) => ({
  jobs: [],
  selectedPlatform: "ALL",
  selectedStatus: "ALL",
  selectedSort: "RRF_DESC",
  activeJobId: null,
  isLoading: false,
  error: null,

  /**
   * 지정된 직무 프로필 ID와 현재 스토어의 필터/정렬 조건으로 공고 목록을 비동기 조회한다.
   *
   * - 동작: 단조 증가 `latestFetchSeq`로 요청 순서를 추적하여, 늦게 도착한 이전 요청의 응답이 최신 상태를 덮어쓰지 않도록 보호한다.
   * - 에러: 최신 요청이 실패한 경우 `extractErrorMessage`로 정규화한 메시지를 `error`에 기록하고 `isLoading`을 해제한다(`useEffect` 자동 조회에서 미처리 거부 방지).
   */
  fetchJobs: async (profileId: number): Promise<void> => {
    const requestSeq = ++latestFetchSeq;
    const { selectedPlatform, selectedStatus, selectedSort } = get();
    set({ isLoading: true, error: null });

    try {
      const jobs = await loggedInvoke<JobPostingCard[], GetJobPostingsParams>(
        "get_job_postings",
        {
          profile_id: profileId,
          platform: selectedPlatform,
          status: selectedStatus,
          order_by: selectedSort,
        },
      );

      if (requestSeq !== latestFetchSeq) {
        return;
      }

      set({ jobs, isLoading: false });
    } catch (err: unknown) {
      if (requestSeq !== latestFetchSeq) {
        return;
      }

      set({
        error: extractErrorMessage(err, "공고 목록 조회에 실패했습니다."),
        isLoading: false,
      });
    }
  },

  /**
   * 지정된 직무 프로필 기준으로 3사 채용 공고 수집 및 RRF 랭킹 파이프라인을 실행한다.
   *
   * - 반환값: 수집·필터링·랭킹·삽입/갱신 요약 객체(`CrawlAndRankSummary`)
   * - 에러: 실패 시 `error` 상태에 정규화된 메시지를 저장한 뒤 호출부로 예외를 다시 던진다.
   */
  crawlJobs: async (profileId: number): Promise<CrawlAndRankSummary> => {
    set({ isLoading: true, error: null });

    try {
      return await loggedInvoke<CrawlAndRankSummary, CrawlJobsParams>(
        "crawl_jobs",
        {
          profile_id: profileId,
        },
      );
    } catch (err: unknown) {
      set({
        error: extractErrorMessage(
          err,
          "공고 수집 및 랭킹 실행에 실패했습니다.",
        ),
      });
      throw err;
    } finally {
      set({ isLoading: false });
    }
  },

  /**
   * 특정 공고를 지원 검토용 활성 세션으로 백엔드에 등록하고 외부 브라우저 열기를 요청한다.
   *
   * - 상태 전이: 성공 시 `activeJobId`를 갱신하고, 해당 공고의 상태가 `'NEW'`인 경우 불변 방식으로 `'VIEWED'`로 전이한다.
   * - 에러: 실패 시 `error` 상태에 메시지를 기록하고 예외를 재전파한다.
   */
  openJobForApply: async (
    jobId: number,
    bounds?: WebviewBounds,
  ): Promise<void> => {
    set({ error: null });
    const targetJob = get().jobs.find((job) => job.id === jobId);
    const resolvedBounds: WebviewBounds = bounds ?? {
      x: 540,
      y: 140,
      width: 780,
      height: 700,
    };

    try {
      await loggedInvoke<void, OpenJobWebviewParams>("open_job_webview", {
        job_id: jobId,
        url: targetJob?.detail_url ?? "",
        resume_title: null,
        bounds: resolvedBounds,
      });

      set((state) => ({
        activeJobId: jobId,
        jobs: state.jobs.map((job) =>
          job.id === jobId && job.status === "NEW"
            ? { ...job, status: "VIEWED" }
            : job,
        ),
      }));
    } catch (err: unknown) {
      set({
        error: extractErrorMessage(
          err,
          "지원용 공고 브라우저 열기에 실패했습니다.",
        ),
      });
      throw err;
    }
  },

  /**
   * 특정 공고의 진행 상태를 수동(`PASS` | `NEW` | `VIEWED`)으로 변경하고 인메모리 목록을 불변 갱신한다.
   *
   * - 에러: 실패 시 `error` 상태에 메시지를 기록하고 예외를 재전파한다.
   */
  updateJobStatus: async (
    jobId: number,
    status: UpdatableJobStatus,
  ): Promise<void> => {
    set({ error: null });

    try {
      await loggedInvoke<void, UpdateJobStatusParams>("update_job_status", {
        job_id: jobId,
        status,
      });

      set((state) => ({
        jobs: state.jobs.map((job) =>
          job.id === jobId ? { ...job, status } : job,
        ),
      }));
    } catch (err: unknown) {
      set({
        error: extractErrorMessage(err, "공고 상태 변경에 실패했습니다."),
      });
      throw err;
    }
  },

  /**
   * 백엔드 `"job-status-changed"` 푸시 이벤트 수신 시 인메모리 공고 상태를 `'APPLIED'`로 즉시 불변 갱신한다.
   *
   * - 동작: `jobs` 배열에서 `jobId`가 일치하는 항목의 `status`만 교체하고, 현재 `activeJobId`가 동일 공고라면 `null`로 해제한다.
   */
  onJobStatusChanged: (jobId: number, newStatus: "APPLIED"): void => {
    set((state) => ({
      jobs: state.jobs.map((job) =>
        job.id === jobId ? { ...job, status: newStatus } : job,
      ),
      activeJobId: state.activeJobId === jobId ? null : state.activeJobId,
    }));
  },

  /**
   * 공고 목록 조회에 사용할 채용 플랫폼 필터 상태를 변경한다.
   */
  setPlatformFilter: (platform: PlatformType): void => {
    set({ selectedPlatform: platform });
  },

  /**
   * 공고 목록 조회에 사용할 지원 상태 필터 상태를 변경한다.
   */
  setStatusFilter: (status: JobStatusType): void => {
    set({ selectedStatus: status });
  },

  /**
   * 공고 목록 조회에 사용할 정렬 기준 상태를 변경한다.
   */
  setSortOrder: (order: JobSortOrder): void => {
    set({ selectedSort: order });
  },
}));
