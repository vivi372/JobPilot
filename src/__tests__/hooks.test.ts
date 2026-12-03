import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { listen, type EventCallback, type UnlistenFn } from "@tauri-apps/api/event";
import {
  useAppSettings,
  useJobPostings,
  useJobProfiles,
  useTauriEvent,
} from "../hooks";
import { useJobStore, useProfileStore, useSettingsStore } from "../store";
import type {
  AppErrorResponse,
  AppSettings,
  CrawlAndRankSummary,
  JobPostingCard,
  JobProfile,
  JobStatusChangedPayload,
  SaveProfileInput,
} from "../types";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(),
}));

const mockedInvoke = vi.mocked(invoke);
const mockedListen = vi.mocked(listen);

function createJobCard(
  overrides: Partial<JobPostingCard> = {},
): JobPostingCard {
  return {
    id: 1,
    platform: "SARAMIN",
    external_id: "ext-1",
    profile_id: 10,
    company_name: "잡파일럿",
    title: "프론트엔드 엔지니어",
    detail_url: "https://example.com/jobs/1",
    deadline: "2026-12-31",
    applicants_count: 8,
    is_remote: 1,
    location: "서울",
    tech_tags: ["TypeScript", "React"],
    rrf_score: 0.95,
    match_score: 92,
    status: "NEW",
    ...overrides,
  };
}

function createProfile(overrides: Partial<JobProfile> = {}): JobProfile {
  return {
    id: 10,
    profile_name: "프론트엔드",
    portfolio_url: "https://github.com/jobpilot",
    tech_tags: ["TypeScript", "React"],
    search_keywords: ["프론트엔드", "React"],
    saramin_resume_title: "기본 이력서",
    jobkorea_resume_title: null,
    incruit_resume_title: null,
    is_active: true,
    ...overrides,
  };
}

function createDeferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

describe("Custom hooks", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.spyOn(console, "groupCollapsed").mockImplementation(() => undefined);
    vi.spyOn(console, "groupEnd").mockImplementation(() => undefined);
    vi.spyOn(console, "log").mockImplementation(() => undefined);
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    vi.spyOn(console, "warn").mockImplementation(() => undefined);

    mockedListen.mockResolvedValue(vi.fn());

    useJobStore.setState({
      jobs: [],
      selectedPlatform: "ALL",
      selectedStatus: "ALL",
      selectedSort: "RRF_DESC",
      activeJobId: null,
      isLoading: false,
      error: null,
    });

    useProfileStore.setState({
      profiles: [],
      activeProfileId: null,
      recommendedKeywords: [],
      isGeneratingKeywords: false,
      isLoading: false,
      error: null,
    });

    useSettingsStore.setState({
      settings: null,
      isSaving: false,
      isLoading: false,
      error: null,
    });
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  describe("useTauriEvent", () => {
    it("마운트 시 listen을 등록하고 언마운트 시 unlisten을 호출한다", async () => {
      const unlistenSpy = vi.fn();
      let capturedCallback: EventCallback<JobStatusChangedPayload> | undefined;
      mockedListen.mockImplementationOnce(async (_eventName, cb) => {
        capturedCallback = cb as EventCallback<JobStatusChangedPayload>;
        return unlistenSpy;
      });

      const handler = vi.fn();
      const { unmount } = renderHook(() =>
        useTauriEvent<JobStatusChangedPayload>("job-status-changed", handler),
      );

      await waitFor(() => {
        expect(mockedListen).toHaveBeenCalledTimes(1);
      });
      expect(mockedListen.mock.calls[0]?.[0]).toBe("job-status-changed");

      // 리스너 등록 promise(.then) 완료 대기
      await act(async () => {
        await Promise.resolve();
      });

      act(() => {
        capturedCallback?.({
          event: "job-status-changed",
          id: 1,
          payload: { job_id: 55, new_status: "APPLIED" },
        });
      });

      expect(handler).toHaveBeenCalledWith({
        job_id: 55,
        new_status: "APPLIED",
      });

      unmount();
      expect(unlistenSpy).toHaveBeenCalledTimes(1);
    });

    it("handler 참조가 변경되어도 재구독하지 않고 항상 최신 handler를 호출한다", async () => {
      let capturedCallback: EventCallback<{ count: number }> | undefined;
      mockedListen.mockImplementationOnce(async (_eventName, cb) => {
        capturedCallback = cb as EventCallback<{ count: number }>;
        return vi.fn();
      });

      const firstHandler = vi.fn();
      const secondHandler = vi.fn();

      const { rerender } = renderHook(
        ({ handler }: { handler: (payload: { count: number }) => void }) =>
          useTauriEvent("ping", handler),
        { initialProps: { handler: firstHandler } },
      );

      await waitFor(() => {
        expect(mockedListen).toHaveBeenCalledTimes(1);
      });

      rerender({ handler: secondHandler });
      expect(mockedListen).toHaveBeenCalledTimes(1);

      act(() => {
        capturedCallback?.({
          event: "ping",
          id: 2,
          payload: { count: 9 },
        });
      });

      expect(firstHandler).not.toHaveBeenCalled();
      expect(secondHandler).toHaveBeenCalledWith({ count: 9 });
    });

    it("언마운트 이후에 listen이 완료되면 즉시 unlisten을 호출하고 이후 이벤트 전달을 무시한다", async () => {
      const deferredListen = createDeferred<UnlistenFn>();
      const unlistenSpy = vi.fn();
      let capturedCallback: EventCallback<JobStatusChangedPayload> | undefined;

      mockedListen.mockImplementationOnce((_eventName, cb) => {
        capturedCallback = cb as EventCallback<JobStatusChangedPayload>;
        return deferredListen.promise;
      });

      const handler = vi.fn();
      const { unmount } = renderHook(() =>
        useTauriEvent<JobStatusChangedPayload>("job-status-changed", handler),
      );

      expect(mockedListen).toHaveBeenCalledTimes(1);

      // listen이 아직 pending인 상태에서 즉시 언마운트한다.
      unmount();
      expect(unlistenSpy).not.toHaveBeenCalled();

      // 언마운트 후 지연되어 resolve되면 즉시 unlisten을 호출해야 한다.
      await act(async () => {
        deferredListen.resolve(unlistenSpy);
        await Promise.resolve();
      });

      expect(unlistenSpy).toHaveBeenCalledTimes(1);

      // 언마운트 후 늦게 이벤트가 도달해도 handler는 호출되지 않는다.
      act(() => {
        capturedCallback?.({
          event: "job-status-changed",
          id: 3,
          payload: { job_id: 99, new_status: "APPLIED" },
        });
      });

      expect(handler).not.toHaveBeenCalled();
    });

    it("listen이 거부되어도 미처리 예외 없이 console.warn으로 안전하게 처리한다", async () => {
      const warnSpy = vi.spyOn(console, "warn");
      mockedListen.mockRejectedValueOnce(new Error("Tauri runtime unavailable"));

      const handler = vi.fn();
      renderHook(() => useTauriEvent("job-status-changed", handler));

      await waitFor(() => {
        expect(warnSpy).toHaveBeenCalledTimes(1);
      });

      expect(String(warnSpy.mock.calls[0]?.[0])).toContain(
        "job-status-changed",
      );
      expect(handler).not.toHaveBeenCalled();
    });
  });

  describe("useJobPostings", () => {
    it("activeProfileId가 설정되면 자동 조회하고 필터/정렬 변경 시 자동 재조회한다", async () => {
      useProfileStore.setState({ activeProfileId: 10 });
      const initialJobs = [createJobCard({ id: 1 })];
      const platformFilteredJobs = [
        createJobCard({ id: 2, platform: "SARAMIN" }),
      ];
      const statusFilteredJobs = [createJobCard({ id: 3, status: "NEW" })];
      const sortedJobs = [createJobCard({ id: 4, deadline: "2026-12-05" })];

      mockedInvoke
        .mockResolvedValueOnce(initialJobs)
        .mockResolvedValueOnce(platformFilteredJobs)
        .mockResolvedValueOnce(statusFilteredJobs)
        .mockResolvedValueOnce(sortedJobs);

      const { result } = renderHook(() => useJobPostings());

      await waitFor(() => {
        expect(result.current.jobs).toEqual(initialJobs);
      });
      expect(mockedInvoke).toHaveBeenNthCalledWith(
        1,
        "get_job_postings",
        expect.objectContaining({
          profile_id: 10,
          platform: "ALL",
          status: "ALL",
          order_by: "RRF_DESC",
        }),
      );

      act(() => {
        result.current.setPlatformFilter("SARAMIN");
      });
      await waitFor(() => {
        expect(result.current.jobs).toEqual(platformFilteredJobs);
      });
      expect(mockedInvoke).toHaveBeenNthCalledWith(
        2,
        "get_job_postings",
        expect.objectContaining({
          profile_id: 10,
          platform: "SARAMIN",
          status: "ALL",
          order_by: "RRF_DESC",
        }),
      );

      act(() => {
        result.current.setStatusFilter("NEW");
      });
      await waitFor(() => {
        expect(result.current.jobs).toEqual(statusFilteredJobs);
      });
      expect(mockedInvoke).toHaveBeenNthCalledWith(
        3,
        "get_job_postings",
        expect.objectContaining({
          profile_id: 10,
          platform: "SARAMIN",
          status: "NEW",
          order_by: "RRF_DESC",
        }),
      );

      act(() => {
        result.current.setSortOrder("DEADLINE_ASC");
      });
      await waitFor(() => {
        expect(result.current.jobs).toEqual(sortedJobs);
      });
      expect(mockedInvoke).toHaveBeenNthCalledWith(
        4,
        "get_job_postings",
        expect.objectContaining({
          profile_id: 10,
          platform: "SARAMIN",
          status: "NEW",
          order_by: "DEADLINE_ASC",
        }),
      );
    });

    it("job-status-changed 이벤트 수신 시 대상 공고를 NEW에서 APPLIED로 불변 갱신하고 activeJobId를 해제한다", async () => {
      let capturedCallback: EventCallback<JobStatusChangedPayload> | undefined;
      mockedListen.mockImplementationOnce(async (eventName, cb) => {
        if (eventName === "job-status-changed") {
          capturedCallback = cb as EventCallback<JobStatusChangedPayload>;
        }
        return vi.fn();
      });

      const job1 = createJobCard({ id: 101, status: "NEW" });
      const job2 = createJobCard({ id: 102, status: "NEW" });
      useProfileStore.setState({ activeProfileId: 10 });
      useJobStore.setState({ activeJobId: 101 });
      mockedInvoke.mockResolvedValueOnce([job1, job2]);

      const { result } = renderHook(() => useJobPostings());

      await waitFor(() => {
        expect(result.current.jobs).toHaveLength(2);
      });

      const beforeJobs = result.current.jobs;
      const beforeTarget = beforeJobs[0];

      act(() => {
        capturedCallback?.({
          event: "job-status-changed",
          id: 10,
          payload: { job_id: 101, new_status: "APPLIED" },
        });
      });

      expect(result.current.jobs).not.toBe(beforeJobs);
      expect(result.current.jobs[0]).not.toBe(beforeTarget);
      expect(result.current.jobs[0]?.status).toBe("APPLIED");
      expect(result.current.jobs[1]?.status).toBe("NEW");
      expect(beforeTarget?.status).toBe("NEW");
      expect(result.current.activeJobId).toBeNull();
    });

    it("activeProfileId가 null이면 refreshJobs와 triggerCrawl이 IPC를 호출하지 않는다", async () => {
      useProfileStore.setState({ activeProfileId: null });

      const { result } = renderHook(() => useJobPostings());

      await act(async () => {
        await result.current.refreshJobs();
      });
      const crawlResult = await act(async () => result.current.triggerCrawl());

      expect(crawlResult).toBeNull();
      expect(mockedInvoke).not.toHaveBeenCalled();
    });

    it("activeProfileId가 있을 때 triggerCrawl은 crawl_jobs 실행 후 get_job_postings를 재조회하고 요약을 반환한다", async () => {
      useProfileStore.setState({ activeProfileId: 25 });
      const initialJobs = [createJobCard({ id: 1, title: "기존 공고" })];
      const crawlSummary: CrawlAndRankSummary = {
        total_fetched: 40,
        filtered_count: 10,
        ranked_count: 30,
        detail_scraped: 15,
        inserted_count: 8,
        updated_count: 2,
      };
      const refreshedJobs = [
        createJobCard({ id: 1, title: "기존 공고" }),
        createJobCard({ id: 2, title: "신규 크롤링 공고" }),
      ];

      mockedInvoke
        .mockResolvedValueOnce(initialJobs)
        .mockResolvedValueOnce(crawlSummary)
        .mockResolvedValueOnce(refreshedJobs);

      const { result } = renderHook(() => useJobPostings());

      await waitFor(() => {
        expect(result.current.jobs).toEqual(initialJobs);
      });

      let summaryResult: CrawlAndRankSummary | null = null;
      await act(async () => {
        summaryResult = await result.current.triggerCrawl();
      });

      expect(summaryResult).toEqual(crawlSummary);
      expect(mockedInvoke).toHaveBeenNthCalledWith(
        2,
        "crawl_jobs",
        expect.objectContaining({ profile_id: 25 }),
      );
      expect(mockedInvoke).toHaveBeenNthCalledWith(
        3,
        "get_job_postings",
        expect.objectContaining({ profile_id: 25 }),
      );
      expect(result.current.jobs).toEqual(refreshedJobs);
    });
  });

  describe("useJobProfiles", () => {
    it("마운트 시 get_profiles를 1회 자동 조회하며 빈 배열 반환 또는 실패 시에도 무한 루프에 빠지지 않는다", async () => {
      mockedInvoke.mockResolvedValueOnce([]);

      const { result, rerender, unmount } = renderHook(() =>
        useJobProfiles(true),
      );

      await waitFor(() => {
        expect(result.current.isLoading).toBe(false);
      });
      rerender();

      expect(mockedInvoke).toHaveBeenCalledTimes(1);
      expect(result.current.profiles).toEqual([]);
      expect(result.current.activeProfile).toBeNull();

      unmount();

      // 에러 시에도 무한 재요청하지 않아야 한다.
      useProfileStore.setState({
        profiles: [],
        activeProfileId: null,
        isLoading: false,
        error: null,
      });
      mockedInvoke.mockClear();
      mockedInvoke.mockRejectedValueOnce({
        code: "DB_ERROR_PROFILES",
        message: "프로필 조회 실패",
        trace_id: "66666666-6666-4666-8666-666666666666",
      } satisfies AppErrorResponse);

      const errorHook = renderHook(() => useJobProfiles(true));
      await waitFor(() => {
        expect(errorHook.result.current.error).toBe("프로필 조회 실패");
      });
      errorHook.rerender();

      expect(mockedInvoke).toHaveBeenCalledTimes(1);
    });

    it("autoFetch=false를 준수하고 activeProfile 파생 계산 및 saveProfile/generateKeywords/setActiveProfileId를 제공한다", async () => {
      const { result } = renderHook(() => useJobProfiles(false));
      expect(mockedInvoke).not.toHaveBeenCalled();

      const saveInput: SaveProfileInput = {
        id: null,
        profile_name: "백엔드",
        portfolio_url: "https://github.com/backend",
        tech_tags: ["Rust", "SQLite"],
        search_keywords: ["Rust 개발자"],
        saramin_resume_title: null,
        jobkorea_resume_title: null,
        incruit_resume_title: null,
      };
      const savedProfile = createProfile({
        id: 30,
        profile_name: "백엔드",
        tech_tags: ["Rust", "SQLite"],
      });
      const secondProfile = createProfile({
        id: 31,
        profile_name: "프론트엔드",
      });

      mockedInvoke.mockResolvedValueOnce(savedProfile);
      await act(async () => {
        await result.current.saveProfile(saveInput);
      });
      expect(result.current.activeProfile).toEqual(savedProfile);

      useProfileStore.setState({
        profiles: [savedProfile, secondProfile],
      });
      act(() => {
        result.current.setActiveProfileId(31);
      });
      expect(result.current.activeProfile).toEqual(secondProfile);

      const keywords = ["Rust 백엔드", "시스템 엔지니어", "SQLite 서버"];
      mockedInvoke.mockResolvedValueOnce(keywords);
      await act(async () => {
        await result.current.generateKeywords("백엔드", ["Rust", "SQLite"]);
      });

      expect(result.current.recommendedKeywords).toEqual(keywords);
    });
  });

  describe("useAppSettings", () => {
    it("마운트 시 get_settings를 1회 자동 조회하며 실패로 settings가 null이어도 무한 루프에 빠지지 않는다", async () => {
      mockedInvoke.mockRejectedValueOnce({
        code: "DB_ERROR_SETTINGS",
        message: "설정 로드 실패",
        trace_id: "77777777-7777-4777-8777-777777777777",
      } satisfies AppErrorResponse);

      const { result, rerender } = renderHook(() => useAppSettings(true));

      await waitFor(() => {
        expect(result.current.error).toBe("설정 로드 실패");
      });
      rerender();

      expect(result.current.settings).toBeNull();
      expect(mockedInvoke).toHaveBeenCalledTimes(1);
    });

    it("autoFetch=false를 준수하고 fetchSettings 및 saveSettings를 정상 위임한다", async () => {
      const { result } = renderHook(() => useAppSettings(false));
      expect(mockedInvoke).not.toHaveBeenCalled();

      const loaded: AppSettings = {
        id: 1,
        gemini_api_key: "key-1",
        blacklist_keywords: ["파견"],
        preferred_locations: ["서울"],
      };
      mockedInvoke.mockResolvedValueOnce(loaded);

      await act(async () => {
        await result.current.fetchSettings();
      });
      expect(result.current.settings).toEqual(loaded);

      const updated: AppSettings = {
        ...loaded,
        preferred_locations: ["서울", "분당"],
      };
      mockedInvoke.mockResolvedValueOnce(undefined);

      await act(async () => {
        await result.current.saveSettings(updated);
      });
      expect(result.current.settings).toEqual(updated);
      expect(mockedInvoke).toHaveBeenLastCalledWith(
        "save_settings",
        expect.objectContaining({ settings: updated }),
      );
    });
  });
});
