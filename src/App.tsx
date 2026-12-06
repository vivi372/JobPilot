import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { X } from "lucide-react";
import { Header, JobFeed, MainLayout, SettingsDrawer } from "./components";
import { useAppSettings, useJobPostings, useJobProfiles } from "./hooks";
import { useTauriEvent } from "./hooks/useTauriEvent";
import { extractErrorMessage, loggedInvoke } from "./services/tauri-client";
import type {
  CloseWebviewParams,
  JobPostingCard,
  JobSortOrder,
  JobStatusType,
  LinkedSocialProvider,
  OpenSocialAuthWebviewParams,
  PlatformType,
  SessionLinkedPayload,
  UpdatableJobStatus,
  UpdateWebviewBoundsParams,
  WebviewBounds,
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
    deleteProfile,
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
    setStatusFilter,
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

  // 좌우 분할 스플릿 뷰어 활성 공고 및 소셜 인증 인앱 오버레이 모달 상태
  const [splitWebviewJob, setSplitWebviewJob] =
    useState<JobPostingCard | null>(null);
  const [socialAuthProvider, setSocialAuthProvider] = useState<Exclude<
    LinkedSocialProvider,
    "NONE"
  > | null>(null);
  const splitWebviewContainerRef = useRef<HTMLDivElement | null>(null);
  const socialAuthContainerRef = useRef<HTMLDivElement | null>(null);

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

  // 앱 초기 로드 및 프로필/공고 변경 시 아직 조회하지 않은 직무 탭에도 전체 유효 공고 수 배지를 즉시 채운다.
  useEffect(() => {
    if (profiles.length === 0) {
      return;
    }

    let cancelled = false;
    void loggedInvoke<Record<string, number>>("get_profile_job_counts")
      .then((countsMap) => {
        if (
          cancelled ||
          !countsMap ||
          typeof countsMap !== "object" ||
          Array.isArray(countsMap)
        ) {
          return;
        }
        setProfileCounts((prev) => {
          const next = { ...prev };
          let changed = false;
          for (const profile of profiles) {
            const rawCount = countsMap[String(profile.id)];
            const resolvedCount =
              typeof rawCount === "number" && Number.isFinite(rawCount)
                ? rawCount
                : 0;
            if (next[profile.id] !== resolvedCount) {
              next[profile.id] = resolvedCount;
              changed = true;
            }
          }
          return changed ? next : prev;
        });
      })
      .catch(() => undefined);

    return () => {
      cancelled = true;
    };
  }, [profiles, jobs.length]);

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
      const nonPassCount = jobs.filter(
        (job) => job.platform !== "INCRUIT" && job.status !== "PASS",
      ).length;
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
   * 피드 상단 `[미열람 비우고 새로 수집]` 클릭 시 활성 프로필의 `NEW` 공고만 비운 뒤 즉시 크롤링을 재실행한다.
   */
  const handleClearNewAndCrawl = useCallback(async () => {
    if (activeProfileId === null) {
      return;
    }

    try {
      await loggedInvoke<number, { profile_id: number }>(
        "clear_new_jobs_for_profile",
        {
          profile_id: activeProfileId,
        },
      );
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
   * 공고 카드의 `[공고 열기 & 지원]` / `[공고 다시 열기]` 클릭 시 우측 60% 좌우 분할 스플릿 뷰어를 연다.
   */
  const handleOpenForApply = useCallback(
    (jobId: number) => {
      const targetJob = jobs.find((job) => job.id === jobId) ?? null;
      if (targetJob) {
        if (typeof window !== "undefined" && typeof window.scrollTo === "function") {
          window.scrollTo(0, 0);
        }
        setIsSettingsOpen(false);
        setSplitWebviewJob(targetJob);
      }
    },
    [jobs],
  );

  /**
   * 우측 스플릿 뷰어 닫기 시 임베디드 자식 웹뷰를 정리하고 전체 목록 뷰로 복귀한다.
   */
  const handleCloseSplitWebview = useCallback(() => {
    setSplitWebviewJob(null);
    void loggedInvoke<void, CloseWebviewParams>("close_webview", {
      label: "job-webview",
    }).catch(() => undefined);
  }, []);

  /**
   * 소셜 인증 인앱 오버레이 모달 닫기 시 자식 웹뷰를 정리한다.
   */
  const handleCloseSocialAuthModal = useCallback(() => {
    setSocialAuthProvider(null);
    void loggedInvoke<void, CloseWebviewParams>("close_webview", {
      label: "social-auth-webview",
    }).catch(() => undefined);
  }, []);

  // 소셜 세션 연동 완료 이벤트(`app://session-linked`) 수신 시 모달 오버레이를 자동으로 닫는다.
  useTauriEvent<SessionLinkedPayload>("app://session-linked", (payload) => {
    if (payload?.provider === "KAKAO" || payload?.provider === "NAVER") {
      setSocialAuthProvider(null);
    }
  });

  // 좌우 분할 스플릿 뷰어(`job-webview`) 마운트 및 창 리사이즈 시 논리 좌표를 동기화한다.
  useEffect(() => {
    const isSplitVisible =
      splitWebviewJob !== null && !isSettingsOpen && socialAuthProvider === null;

    if (!isSplitVisible || !splitWebviewJob) {
      void loggedInvoke<void, CloseWebviewParams>("close_webview", {
        label: "job-webview",
      }).catch(() => undefined);
      return;
    }

    const measureBounds = (): WebviewBounds => {
      const rect = splitWebviewContainerRef.current?.getBoundingClientRect();
      if (!rect || rect.width < 100 || rect.height < 100) {
        return { x: 540, y: 140, width: 780, height: 700 };
      }
      return {
        x: Math.round(rect.left),
        y: Math.round(rect.top),
        width: Math.round(rect.width),
        height: Math.round(rect.height),
      };
    };

    let cancelled = false;
    const rafId = requestAnimationFrame(() => {
      if (cancelled) return;
      void openJobForApply(splitWebviewJob.id, measureBounds()).catch((err) => {
        if (!cancelled) {
          showErrorToast(err);
        }
      });
    });

    const syncBounds = () => {
      if (cancelled) return;
      void loggedInvoke<void, UpdateWebviewBoundsParams>(
        "update_webview_bounds",
        {
          label: "job-webview",
          bounds: measureBounds(),
        },
      ).catch(() => undefined);
    };

    window.addEventListener("resize", syncBounds);
    const resizeObserver =
      typeof ResizeObserver !== "undefined" && splitWebviewContainerRef.current
        ? new ResizeObserver(syncBounds)
        : null;
    if (resizeObserver && splitWebviewContainerRef.current) {
      resizeObserver.observe(splitWebviewContainerRef.current);
    }

    return () => {
      cancelled = true;
      cancelAnimationFrame(rafId);
      window.removeEventListener("resize", syncBounds);
      resizeObserver?.disconnect();
    };
  }, [
    splitWebviewJob,
    isSettingsOpen,
    socialAuthProvider,
    openJobForApply,
    showErrorToast,
  ]);

  // 소셜 인증 인앱 오버레이 모달(`social-auth-webview`) 마운트 및 창 리사이즈 시 좌표를 동기화한다.
  useEffect(() => {
    if (!socialAuthProvider) {
      return;
    }

    const measureBounds = (): WebviewBounds => {
      const rect = socialAuthContainerRef.current?.getBoundingClientRect();
      if (!rect || rect.width < 100 || rect.height < 100) {
        return { x: 430, y: 120, width: 500, height: 650 };
      }
      return {
        x: Math.round(rect.left),
        y: Math.round(rect.top),
        width: Math.round(rect.width),
        height: Math.round(rect.height),
      };
    };

    let cancelled = false;
    const rafId = requestAnimationFrame(() => {
      if (cancelled) return;
      void loggedInvoke<void, OpenSocialAuthWebviewParams>(
        "open_social_auth_webview",
        {
          provider: socialAuthProvider,
          bounds: measureBounds(),
        },
      ).catch((err) => {
        if (!cancelled) {
          showErrorToast(err);
          setSocialAuthProvider(null);
        }
      });
    });

    const syncBounds = () => {
      if (cancelled) return;
      void loggedInvoke<void, UpdateWebviewBoundsParams>(
        "update_webview_bounds",
        {
          label: "social-auth-webview",
          bounds: measureBounds(),
        },
      ).catch(() => undefined);
    };

    window.addEventListener("resize", syncBounds);
    const resizeObserver =
      typeof ResizeObserver !== "undefined" && socialAuthContainerRef.current
        ? new ResizeObserver(syncBounds)
        : null;
    if (resizeObserver && socialAuthContainerRef.current) {
      resizeObserver.observe(socialAuthContainerRef.current);
    }

    return () => {
      cancelled = true;
      cancelAnimationFrame(rafId);
      window.removeEventListener("resize", syncBounds);
      resizeObserver?.disconnect();
    };
  }, [socialAuthProvider, showErrorToast]);

  // 화면 표시용 공고 목록 필터링: 인크루트 제외, `PASS` 필터 선택 시 외에는 PASS 공고 제외, `hideApplied` 활성 시 APPLIED 공고 제외
  const visibleJobs = useMemo(
    () =>
      jobs.filter((job) => {
        if (job.platform === "INCRUIT") {
          return false;
        }
        if (selectedStatus === "APPLIED" && job.status !== "APPLIED") {
          return false;
        }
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
  const isSplitActive =
    splitWebviewJob !== null && !isSettingsOpen && socialAuthProvider === null;
  const isScrollLocked =
    isSplitActive || isSettingsOpen || socialAuthProvider !== null;

  return (
    <MainLayout
      hasGeminiKey={hasGeminiKey}
      activeJobId={activeJobId}
      fullBleed={isSplitActive}
      lockScroll={isScrollLocked}
      header={
        <Header
          profiles={profiles}
          activeProfileId={activeProfileId}
          profileJobCounts={profileCounts}
          selectedPlatform={selectedPlatform}
          selectedSort={selectedSort}
          hideApplied={hideApplied}
          onlyApplied={selectedStatus === "APPLIED"}
          isCrawling={isLoading}
          onSelectProfile={setActiveProfileId}
          onSelectPlatform={setPlatformFilter}
          onChangeSort={setSortOrder}
          onToggleHideApplied={() => {
            const nextHide = !hideApplied;
            setHideApplied(nextHide);
            if (nextHide && selectedStatus === "APPLIED") {
              setStatusFilter("ALL");
            }
          }}
          onToggleOnlyApplied={() => {
            if (selectedStatus === "APPLIED") {
              setStatusFilter("ALL");
            } else {
              setHideApplied(false);
              setStatusFilter("APPLIED");
            }
          }}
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
          onDeleteProfile={deleteProfile}
          onGenerateKeywords={generateKeywords}
          settings={settings}
          recommendedBlacklist={recommendedBlacklist}
          isRecommendingBlacklist={isRecommendingBlacklist}
          isSavingSettings={isSavingSettings}
          onSaveSettings={saveSettings}
          onRecommendBlacklist={recommendBlacklist}
          onOpenSocialAuth={(provider) => setSocialAuthProvider(provider)}
        />
      }
      socialAuthModal={
        socialAuthProvider ? (
          <div
            role="dialog"
            aria-modal="true"
            aria-label="소셜 계정 인앱 인증"
            className="fixed inset-0 z-[60] bg-black/70 backdrop-blur-xs flex items-center justify-center p-4"
          >
            <div className="bg-[#0B1424] border border-[#1C3050] rounded-2xl shadow-2xl overflow-hidden flex flex-col">
              <div className="h-11 px-4 flex items-center justify-between border-b border-[#182944] bg-[#08101E]">
                <span className="text-xs font-bold text-white">
                  [JobPilot]{" "}
                  {socialAuthProvider === "KAKAO" ? "카카오" : "네이버"} 계정
                  연동 로그인
                </span>
                <button
                  type="button"
                  onClick={handleCloseSocialAuthModal}
                  aria-label="소셜 로그인 창 닫기"
                  className="p-1.5 rounded-lg text-[#8CA6CA] hover:text-white hover:bg-[#162845] transition-colors"
                >
                  <X className="w-4 h-4" />
                </button>
              </div>
              <div
                ref={socialAuthContainerRef}
                className="w-[500px] h-[650px] max-w-[92vw] max-h-[80vh] bg-[#060B14]"
              />
            </div>
          </div>
        ) : null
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
      {isSplitActive && splitWebviewJob ? (
        <div className="flex-1 flex gap-3 min-h-0 overflow-hidden">
          {/* 좌측 40%: 공고 목록 피드 */}
          <div className="w-[40%] min-w-[360px] overflow-y-auto pr-1">
            <JobFeed
              jobs={visibleJobs}
              profiles={profiles}
              activeProfile={activeProfile}
              activeJobId={activeJobId}
              blacklistKeywords={activeProfile?.blacklist_keywords ?? []}
              isLoading={isLoading}
              hasProfiles={profiles.length > 0}
              onlyApplied={selectedStatus === "APPLIED"}
              onPassJob={(job) => {
                void handlePassJob(job);
              }}
              onOpenForApply={(jobId) => {
                handleOpenForApply(jobId);
              }}
              onOpenSettings={() => setIsSettingsOpen(true)}
              onTriggerCrawl={() => {
                void handleTriggerCrawl();
              }}
              onClearNewAndTriggerCrawl={() => {
                void handleClearNewAndCrawl();
              }}
              onShowAllJobs={() => setStatusFilter("ALL")}
            />
          </div>

          {/* 우측 60%: 인앱 공고 스플릿 웹뷰 영역 */}
          <div className="w-[60%] flex flex-col rounded-2xl border border-[#182944] bg-[#060B14] overflow-hidden">
            <div className="h-10 px-3 flex items-center justify-between border-b border-[#182944] bg-[#0B1424] shrink-0">
              <span className="text-xs font-semibold text-slate-200 truncate pr-3">
                [JobPilot 지원] {splitWebviewJob.company_name} -{" "}
                {splitWebviewJob.title}
              </span>
              <button
                type="button"
                onClick={handleCloseSplitWebview}
                className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-[#162744] hover:bg-[#1E345A] text-[11px] font-semibold text-slate-200 shrink-0"
              >
                <X className="w-3.5 h-3.5" />
                <span>닫기</span>
              </button>
            </div>
            <div
              ref={splitWebviewContainerRef}
              className="flex-1 w-full bg-[#060B14]"
            />
          </div>
        </div>
      ) : (
        <JobFeed
          jobs={visibleJobs}
          profiles={profiles}
          activeProfile={activeProfile}
          activeJobId={activeJobId}
          blacklistKeywords={activeProfile?.blacklist_keywords ?? []}
          isLoading={isLoading}
          hasProfiles={profiles.length > 0}
          onlyApplied={selectedStatus === "APPLIED"}
          onPassJob={(job) => {
            void handlePassJob(job);
          }}
          onOpenForApply={(jobId) => {
            handleOpenForApply(jobId);
          }}
          onOpenSettings={() => setIsSettingsOpen(true)}
          onTriggerCrawl={() => {
            void handleTriggerCrawl();
          }}
          onClearNewAndTriggerCrawl={() => {
            void handleClearNewAndCrawl();
          }}
          onShowAllJobs={() => setStatusFilter("ALL")}
        />
      )}
    </MainLayout>
  );
}

export default App;
