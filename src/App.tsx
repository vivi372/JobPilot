import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Header, JobFeed, MainLayout, SettingsDrawer } from "./components";
import { useAppSettings, useJobPostings, useJobProfiles } from "./hooks";
import { extractErrorMessage } from "./services/tauri-client";
import type {
  JobPostingCard,
  JobSortOrder,
  JobStatusType,
  PlatformType,
  UpdatableJobStatus,
} from "./types";

/**
 * 패스(`PASS`) 처리 후 하단 되돌리기(Undo) 토스트를 자동으로 닫기까지의 대기 시간(ms).
 */
const UNDO_TOAST_DURATION_MS = 3500;

/**
 * 패스 되돌리기 토스트에서 이전 상태를 복원하기 위해 보관하는 로컬 상태 인터페이스.
 */
interface UndoToastState {
  /** 숨김 처리된 공고 ID */
  jobId: number;
  /** 패스 직전의 원래 진행 상태 (`NEW` 또는 `VIEWED`) */
  previousStatus: UpdatableJobStatus;
  /** 토스트 안내 문구에 표시할 기업명 */
  companyName: string;
}

/**
 * 상단 우측 오류 알림 토스트의 식별자와 메시지를 보관하는 로컬 상태 인터페이스.
 */
interface ErrorToastState {
  /** 동일 에러 메시지 재발생 시에도 새 토스트로 구분하기 위한 단조 증가 시퀀스 ID */
  id: number;
  /** 사용자에게 노출할 정규화된 오류 메시지 */
  message: string;
}

/**
 * JobPilot 데스크톱 애플리케이션의 최상위 루트 통합 컴포넌트.
 *
 * - 단일 마운트 원칙: Task 08 커스텀 훅(`useJobProfiles`, `useAppSettings`, `useJobPostings`)은 본 컴포넌트에서만 1회 마운트하여
 *   `"job-status-changed"` 실시간 이벤트 구독과 자동 조회가 앱 생명주기 동안 중복 없이 유지되도록 보장한다.
 * - 책임: 직무 프로필별 공고 수 캐시, `PASS`/`APPLIED` 가시성 필터링, 비동기 IPC `try/catch` 오류 토스트, 3.5초 패스 되돌리기 토스트 및 설정 드로어 개폐를 조율한다.
 */
export function App() {
  // Task 08 도메인 훅 단일 마운트 (실시간 Tauri 이벤트 리스너 및 스토어 자동 동기화 활성화)
  const {
    profiles,
    activeProfile,
    activeProfileId,
    recommendedKeywords,
    isGeneratingKeywords,
    isLoading: isProfileLoading,
    error: profileError,
    saveProfile,
    generateKeywords,
    setActiveProfileId,
  } = useJobProfiles(true);

  const {
    settings,
    recommendedBlacklist,
    isRecommendingBlacklist,
    isSaving: isSavingSettings,
    error: settingsError,
    saveSettings,
    recommendBlacklist,
  } = useAppSettings(true);

  const {
    jobs,
    selectedPlatform,
    selectedStatus,
    selectedSort,
    activeJobId,
    isLoading,
    error: jobError,
    triggerCrawl,
    openJobForApply,
    updateJobStatus,
    setPlatformFilter,
    setSortOrder,
  } = useJobPostings();

  // 순수 UI 제어 로컬 상태 (드로어 열림, 지원완료 숨김 토글, Undo/Error 토스트, 프로필 탭별 공고 수 캐시)
  const [isSettingsOpen, setIsSettingsOpen] = useState(false);
  const [hideApplied, setHideApplied] = useState(false);
  const [undoToast, setUndoToast] = useState<UndoToastState | null>(null);
  const [toastError, setToastError] = useState<ErrorToastState | null>(null);
  const [profileCounts, setProfileCounts] = useState<
    Record<number, number | undefined>
  >({});

  // 단조 증가 오류 토스트 ID 시퀀스 및 이전 스토어 오류 스냅샷 추적기
  const errorSeqRef = useRef(0);
  const prevStoreErrorsRef = useRef<{
    job: string | null;
    profile: string | null;
    settings: string | null;
  }>({
    job: null,
    profile: null,
    settings: null,
  });

  // 패스 Undo 토스트 3.5초 자동 닫힘 타이머 참조
  const undoTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  // 프로필·필터·정렬 쿼리 전환 중 이전(stale) 공고 배열로 profileCounts가 오염되지 않도록 보호하는 추적기
  const prevQueryRef = useRef<{
    profileId: number | null;
    platform: PlatformType;
    status: JobStatusType;
    sort: JobSortOrder;
  }>({
    profileId: null,
    platform: selectedPlatform,
    status: selectedStatus,
    sort: selectedSort,
  });
  const isQuerySyncPendingRef = useRef(false);
  const sawLoadingRef = useRef(false);
  const prevJobsAtQueryStartRef = useRef<JobPostingCard[]>(jobs);
  const lastFetchSucceededRef = useRef(false);

  /**
   * 대기 중인 Undo 토스트 자동 닫힘 타이머가 존재하면 즉시 해제한다.
   */
  const clearUndoTimer = useCallback(() => {
    if (undoTimerRef.current !== null) {
      clearTimeout(undoTimerRef.current);
      undoTimerRef.current = null;
    }
  }, []);

  /**
   * 단조 증가 ID를 부여해 새로운 오류 알림 토스트를 표시한다.
   * - 사용자가 이전 토스트를 닫은 뒤 동일한 문구의 오류가 재발생해도 새 `id`로 즉시 재노출된다.
   */
  const pushErrorToast = useCallback((rawMessage: string) => {
    const trimmed = rawMessage.trim();
    if (!trimmed) {
      return;
    }

    errorSeqRef.current += 1;
    setToastError({
      id: errorSeqRef.current,
      message: trimmed,
    });
  }, []);

  /**
   * `catch` 블록에서 포착한 알 수 없는 예외 객체를 사용자 친화적 문자열로 정규화하여 오류 토스트를 띄운다.
   */
  const showErrorToast = useCallback(
    (err: unknown) => {
      pushErrorToast(extractErrorMessage(err));
    },
    [pushErrorToast],
  );

  // 스토어 오류(`jobError`, `profileError`, `settingsError`)가 null/이전값에서 새로운 오류로 전이될 때 토스트를 노출한다.
  useEffect(() => {
    const prev = prevStoreErrorsRef.current;

    if (jobError && jobError !== prev.job) {
      pushErrorToast(jobError);
    }
    if (profileError && profileError !== prev.profile) {
      pushErrorToast(profileError);
    }
    if (settingsError && settingsError !== prev.settings) {
      pushErrorToast(settingsError);
    }

    prevStoreErrorsRef.current = {
      job: jobError,
      profile: profileError,
      settings: settingsError,
    };
  }, [jobError, profileError, settingsError, pushErrorToast]);

  // Undo 토스트가 활성화되면 3,500ms 후 자동 닫힘을 예약하고, 새 패스 발생/언마운트 시 기존 타이머를 정리한다.
  useEffect(() => {
    clearUndoTimer();

    if (!undoToast) {
      return;
    }

    undoTimerRef.current = setTimeout(() => {
      undoTimerRef.current = null;
      setUndoToast(null);
    }, UNDO_TOAST_DURATION_MS);

    return () => {
      clearUndoTimer();
    };
  }, [undoToast, clearUndoTimer]);

  // 쿼리 전환 동기화가 완료되고 전체 플랫폼·전체 상태 조회가 정상 성공한 시점에만 현재 활성 프로필의 비-PASS 공고 수를 갱신한다.
  useEffect(() => {
    if (activeProfileId === null) {
      // 활성 프로필이 해제된 경우 대기 중인 동기화 상태와 마지막 조회 성공 여부를 모두 초기화한다.
      isQuerySyncPendingRef.current = false;
      sawLoadingRef.current = false;
      lastFetchSucceededRef.current = false;
      prevQueryRef.current = {
        profileId: null,
        platform: selectedPlatform,
        status: selectedStatus,
        sort: selectedSort,
      };
      return;
    }

    const prevQuery = prevQueryRef.current;
    const queryChanged =
      prevQuery.profileId !== activeProfileId ||
      prevQuery.platform !== selectedPlatform ||
      prevQuery.status !== selectedStatus ||
      prevQuery.sort !== selectedSort;

    if (queryChanged) {
      // 프로필 또는 필터·정렬 조건이 바뀐 직후 커밋에서는 아직 fetchJobs 결과가 반영되지 않은 stale jobs가 남아 있으므로 동기화 대기 상태로 전환하고 카운트 갱신을 보류한다.
      prevQueryRef.current = {
        profileId: activeProfileId,
        platform: selectedPlatform,
        status: selectedStatus,
        sort: selectedSort,
      };
      isQuerySyncPendingRef.current = true;
      sawLoadingRef.current = isLoading;
      prevJobsAtQueryStartRef.current = jobs;
      return;
    }

    if (isLoading) {
      // 새 쿼리의 비동기 로딩 시작이 실제로 관측되었음을 기록하고 응답 완료 전까지 카운트 반영을 보류한다.
      sawLoadingRef.current = true;
      return;
    }

    if (isQuerySyncPendingRef.current) {
      if (jobError !== null) {
        // 쿼리 전환 후 조회가 실패한 경우 이전 프로필·필터의 stale jobs로 카운트가 오염되지 않도록 실패 상태로 확정하고 반환한다.
        isQuerySyncPendingRef.current = false;
        sawLoadingRef.current = false;
        lastFetchSucceededRef.current = false;
        return;
      }

      if (sawLoadingRef.current || jobs !== prevJobsAtQueryStartRef.current) {
        // 로딩 사이클을 거쳤거나 공고 배열 참조가 새로 갱신된 경우에만 새 쿼리 응답 완료로 인정한다.
        isQuerySyncPendingRef.current = false;
        sawLoadingRef.current = false;
        lastFetchSucceededRef.current = true;
      } else {
        // 아직 새 쿼리의 로딩이나 데이터 교체가 시작되지 않은 중간 렌더이므로 대기 상태를 유지한다.
        return;
      }
    } else if (sawLoadingRef.current) {
      // 동일 쿼리에서의 재시도/크롤링(`isLoading: true -> false`) 완료 시 성공 여부를 갱신한다.
      sawLoadingRef.current = false;
      if (jobError !== null) {
        lastFetchSucceededRef.current = false;
        return;
      }
      lastFetchSucceededRef.current = true;
    }

    // 동기화 대기가 종료되고 최근 조회가 성공했으며 전체 플랫폼·전체 상태 보기일 때만 비-PASS 공고 수를 갱신한다.
    if (
      !isQuerySyncPendingRef.current &&
      lastFetchSucceededRef.current &&
      selectedPlatform === "ALL" &&
      selectedStatus === "ALL"
    ) {
      const nonPassCount = jobs.filter((job) => job.status !== "PASS").length;
      setProfileCounts((prev) => {
        if (prev[activeProfileId] === nonPassCount) {
          return prev;
        }
        return {
          ...prev,
          [activeProfileId]: nonPassCount,
        };
      });
    }
  }, [
    activeProfileId,
    selectedPlatform,
    selectedStatus,
    selectedSort,
    isLoading,
    jobError,
    jobs,
  ]);

  /**
   * 상단 `[새로고침]` 및 빈 상태 수집 시작 버튼 클릭 시 활성 프로필 기준 3사 크롤링 및 RRF 랭킹을 실행한다.
   */
  const handleTriggerCrawl = useCallback(async () => {
    if (activeProfileId === null) {
      return;
    }

    try {
      await triggerCrawl();
    } catch (err: unknown) {
      showErrorToast(err);
    }
  }, [activeProfileId, triggerCrawl, showErrorToast]);

  /**
   * 공고 카드의 `[패스]` 버튼 클릭 시 상태를 `PASS`로 전환하고, 성공한 경우에만 3.5초 Undo 토스트를 표시한다.
   * - `APPLIED` 상태는 `UpdatableJobStatus`로 Undo 복원이 불가하므로 처리를 건너뛴다.
   */
  const handlePassJob = useCallback(
    async (job: JobPostingCard) => {
      if (job.status === "APPLIED") {
        return;
      }

      // 패스 직전의 상태를 정확히 보존해 되돌리기 시 `VIEWED` 또는 `NEW`로 복구한다.
      const previousStatus: UpdatableJobStatus =
        job.status === "VIEWED" ? "VIEWED" : "NEW";

      try {
        await updateJobStatus(job.id, "PASS");
        setUndoToast({
          jobId: job.id,
          previousStatus,
          companyName: job.company_name,
        });
      } catch (err: unknown) {
        // IPC 실패 시 목록 숨김이 확정되지 않았으므로 Undo 토스트를 절대 띄우지 않는다.
        showErrorToast(err);
      }
    },
    [updateJobStatus, showErrorToast],
  );

  /**
   * 하단 Undo 토스트의 `[되돌리기]` 클릭 시 직전 상태(`NEW` 또는 `VIEWED`)로 복원하고 토스트를 닫는다.
   */
  const handleUndoPass = useCallback(async () => {
    if (!undoToast) {
      return;
    }

    try {
      await updateJobStatus(undoToast.jobId, undoToast.previousStatus);
      setUndoToast(null);
    } catch (err: unknown) {
      showErrorToast(err);
    }
  }, [undoToast, updateJobStatus, showErrorToast]);

  /**
   * 공고 카드의 `[공고 열기 & 지원]` / `[공고 다시 열기]` 클릭 시 활성 지원 세션 등록 및 외부 브라우저 열기를 요청한다.
   */
  const handleOpenForApply = useCallback(
    async (jobId: number) => {
      try {
        await openJobForApply(jobId);
      } catch (err: unknown) {
        showErrorToast(err);
      }
    },
    [openJobForApply, showErrorToast],
  );

  // 화면 표시용 공고 목록 필터링: `PASS` 필터 선택 시 외에는 PASS 공고 제외, `hideApplied` 활성 시 APPLIED 공고 제외
  const visibleJobs = useMemo(
    () =>
      jobs.filter((job) => {
        if (selectedStatus !== "PASS" && job.status === "PASS") {
          return false;
        }
        if (hideApplied && job.status === "APPLIED") {
          return false;
        }
        return true;
      }),
    [jobs, selectedStatus, hideApplied],
  );

  const hasGeminiKey = Boolean(settings?.gemini_api_key?.trim());

  return (
    <MainLayout
      hasGeminiKey={hasGeminiKey}
      activeJobId={activeJobId}
      header={
        <Header
          profiles={profiles}
          activeProfileId={activeProfileId}
          profileJobCounts={profileCounts}
          selectedPlatform={selectedPlatform}
          selectedSort={selectedSort}
          hideApplied={hideApplied}
          isCrawling={isLoading}
          onSelectProfile={setActiveProfileId}
          onSelectPlatform={setPlatformFilter}
          onChangeSort={setSortOrder}
          onToggleHideApplied={() => setHideApplied((prev) => !prev)}
          onTriggerCrawl={() => {
            void handleTriggerCrawl();
          }}
          onOpenSettings={() => setIsSettingsOpen(true)}
        />
      }
      drawer={
        <SettingsDrawer
          isOpen={isSettingsOpen}
          onClose={() => setIsSettingsOpen(false)}
          profiles={profiles}
          activeProfileId={activeProfileId}
          recommendedKeywords={recommendedKeywords}
          isGeneratingKeywords={isGeneratingKeywords}
          isSavingProfile={isProfileLoading}
          onSaveProfile={saveProfile}
          onGenerateKeywords={generateKeywords}
          settings={settings}
          recommendedBlacklist={recommendedBlacklist}
          isRecommendingBlacklist={isRecommendingBlacklist}
          isSavingSettings={isSavingSettings}
          onSaveSettings={saveSettings}
          onRecommendBlacklist={recommendBlacklist}
        />
      }
      undoToast={
        undoToast
          ? {
              companyName: undoToast.companyName,
              onUndo: () => {
                void handleUndoPass();
              },
              onDismiss: () => setUndoToast(null),
            }
          : null
      }
      errorToast={
        toastError
          ? {
              message: toastError.message,
              onDismiss: () => setToastError(null),
            }
          : null
      }
    >
      <JobFeed
        jobs={visibleJobs}
        profiles={profiles}
        activeProfile={activeProfile}
        activeJobId={activeJobId}
        blacklistKeywords={settings?.blacklist_keywords ?? []}
        isLoading={isLoading}
        hasProfiles={profiles.length > 0}
        onPassJob={(job) => {
          void handlePassJob(job);
        }}
        onOpenForApply={(jobId) => {
          void handleOpenForApply(jobId);
        }}
        onOpenSettings={() => setIsSettingsOpen(true)}
        onTriggerCrawl={() => {
          void handleTriggerCrawl();
        }}
      />
    </MainLayout>
  );
}

export default App;
