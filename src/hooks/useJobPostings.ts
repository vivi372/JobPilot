import { useCallback, useEffect } from "react";
import { useJobStore, useProfileStore } from "../store";
import type {
  CrawlAndRankSummary,
  JobAppliedPayload,
  JobStatusChangedPayload,
  UseJobPostingsResult,
} from "../types";
import { useTauriEvent } from "./useTauriEvent";

/**
 * 채용 공고 목록 조회, 필터·정렬 연동, 크롤링 트리거 및 실시간 지원 완료 이벤트 구독을 캡슐화한 커스텀 훅.
 *
 * - 목적: `useJobStore`와 `useProfileStore`의 `activeProfileId`를 연결해 필터/정렬/활성 프로필 변경 시 공고 목록을 자동 재조회하고, `"job-status-changed"` 푸시 이벤트 수신 시 공고 상태를 `'APPLIED'`로 즉시 불변 갱신한다.
 * - 입력: 없음
 * - 반환값: 공고 목록, 필터/정렬 상태, 활성 공고 ID, 로딩/에러 상태 및 공고 제어 액션이 담긴 `UseJobPostingsResult` 객체
 * - 에러: 자동 조회(`fetchJobs`) 실패는 스토어의 `error` 상태에 기록되며, 수동 액션(`triggerCrawl`, `openJobForApply`, `updateJobStatus`) 실패 시에는 스토어 `error` 갱신 후 호출부로 예외를 전파한다.
 */
export function useJobPostings(): UseJobPostingsResult {
  const jobs = useJobStore((state) => state.jobs);
  const selectedPlatform = useJobStore((state) => state.selectedPlatform);
  const selectedStatus = useJobStore((state) => state.selectedStatus);
  const selectedSort = useJobStore((state) => state.selectedSort);
  const activeJobId = useJobStore((state) => state.activeJobId);
  const isLoading = useJobStore((state) => state.isLoading);
  const error = useJobStore((state) => state.error);
  const fetchJobs = useJobStore((state) => state.fetchJobs);
  const crawlJobs = useJobStore((state) => state.crawlJobs);
  const openJobForApply = useJobStore((state) => state.openJobForApply);
  const updateJobStatus = useJobStore((state) => state.updateJobStatus);
  const setPlatformFilter = useJobStore((state) => state.setPlatformFilter);
  const setStatusFilter = useJobStore((state) => state.setStatusFilter);
  const setSortOrder = useJobStore((state) => state.setSortOrder);

  const activeProfileId = useProfileStore((state) => state.activeProfileId);

  useTauriEvent<JobStatusChangedPayload>("job-status-changed", (payload) => {
    useJobStore
      .getState()
      .onJobStatusChanged(payload.job_id, payload.new_status);
  });

  useTauriEvent<JobAppliedPayload>("app://job-applied", (payload) => {
    if (typeof payload?.jobId === "number") {
      useJobStore.getState().onJobStatusChanged(payload.jobId, "APPLIED");
    }
  });

  useEffect(() => {
    if (activeProfileId !== null) {
      void fetchJobs(activeProfileId);
    }
  }, [
    activeProfileId,
    selectedPlatform,
    selectedStatus,
    selectedSort,
    fetchJobs,
  ]);

  const refreshJobs = useCallback((): Promise<void> => {
    if (activeProfileId === null) {
      return Promise.resolve();
    }
    return fetchJobs(activeProfileId);
  }, [activeProfileId, fetchJobs]);

  const triggerCrawl =
    useCallback(async (): Promise<CrawlAndRankSummary | null> => {
      if (activeProfileId === null) {
        return null;
      }
      const summary = await crawlJobs(activeProfileId);
      await fetchJobs(activeProfileId);
      return summary;
    }, [activeProfileId, crawlJobs, fetchJobs]);

  return {
    jobs,
    selectedPlatform,
    selectedStatus,
    selectedSort,
    activeJobId,
    isLoading,
    error,
    activeProfileId,
    refreshJobs,
    triggerCrawl,
    openJobForApply,
    updateJobStatus,
    setPlatformFilter,
    setStatusFilter,
    setSortOrder,
  };
}
