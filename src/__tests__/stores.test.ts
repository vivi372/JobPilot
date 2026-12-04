import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { useJobStore, useProfileStore, useSettingsStore } from "../store";
import type {
  AppErrorResponse,
  AppSettings,
  CrawlAndRankSummary,
  JobPostingCard,
  JobProfile,
  SaveProfileInput,
} from "../types";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

const UUID_V4_REGEX =
  /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;

const mockedInvoke = vi.mocked(invoke);

function createJobCard(
  overrides: Partial<JobPostingCard> = {},
): JobPostingCard {
  return {
    id: 1,
    platform: "SARAMIN",
    external_id: "ext-1",
    profile_id: 10,
    company_name: "잡파일럿랩",
    title: "프론트엔드 개발자",
    detail_url: "https://example.com/jobs/1",
    deadline: "2026-12-31",
    applicants_count: 5,
    is_remote: 1,
    location: "서울 강남구",
    tech_tags: ["TypeScript", "React"],
    rrf_score: 0.91,
    match_score: 90,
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
    search_keywords: ["프론트엔드 개발자", "React 엔지니어"],
    saramin_resume_title: "사람인 기본 이력서",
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

describe("Zustand stores", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.spyOn(console, "groupCollapsed").mockImplementation(() => undefined);
    vi.spyOn(console, "groupEnd").mockImplementation(() => undefined);
    vi.spyOn(console, "log").mockImplementation(() => undefined);
    vi.spyOn(console, "error").mockImplementation(() => undefined);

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
    vi.restoreAllMocks();
  });

  describe("useJobStore", () => {
    it("fetchJobs는 get_job_postings를 호출해 공고 목록을 반영한다", async () => {
      const mockJobs = [
        createJobCard({ id: 1, status: "NEW" }),
        createJobCard({ id: 2, platform: "JOBKOREA", status: "VIEWED" }),
      ];
      mockedInvoke.mockResolvedValueOnce(mockJobs);

      await useJobStore.getState().fetchJobs(10);

      expect(mockedInvoke).toHaveBeenCalledTimes(1);
      const [cmd, payload] = mockedInvoke.mock.calls[0] as [
        string,
        Record<string, unknown>,
      ];
      expect(cmd).toBe("get_job_postings");
      expect(payload).toMatchObject({
        profile_id: 10,
        platform: "ALL",
        status: "ALL",
        order_by: "RRF_DESC",
      });
      expect(payload.traceId).toMatch(UUID_V4_REGEX);
      expect(payload.trace_id).toBe(payload.traceId);

      const state = useJobStore.getState();
      expect(state.jobs).toEqual(mockJobs);
      expect(state.isLoading).toBe(false);
      expect(state.error).toBeNull();
    });

    it("fetchJobs는 out-of-order stale 응답이 최신 결과나 isLoading 상태를 덮어쓰지 않도록 보호한다", async () => {
      const firstRequest = createDeferred<JobPostingCard[]>();
      const secondRequest = createDeferred<JobPostingCard[]>();
      const staleJobs = [createJobCard({ id: 100, title: "오래된 공고" })];
      const freshJobs = [createJobCard({ id: 200, title: "최신 공고" })];

      mockedInvoke
        .mockReturnValueOnce(firstRequest.promise)
        .mockReturnValueOnce(secondRequest.promise);

      const p1 = useJobStore.getState().fetchJobs(10);
      expect(useJobStore.getState().isLoading).toBe(true);

      const p2 = useJobStore.getState().fetchJobs(10);
      expect(useJobStore.getState().isLoading).toBe(true);

      // 1번 요청이 먼저 도착하더라도 이미 2번 요청이 시작되었으므로 무시되어야 하며 isLoading도 유지되어야 한다.
      firstRequest.resolve(staleJobs);
      await p1;

      expect(useJobStore.getState().jobs).toEqual([]);
      expect(useJobStore.getState().isLoading).toBe(true);

      // 2번 요청이 도착하면 최신 공고 목록이 반영되고 isLoading이 해제된다.
      secondRequest.resolve(freshJobs);
      await p2;

      expect(useJobStore.getState().jobs).toEqual(freshJobs);
      expect(useJobStore.getState().isLoading).toBe(false);
    });

    it("fetchJobs는 최신 요청 이후에 도착한 stale 실패 응답도 무시한다", async () => {
      const firstRequest = createDeferred<JobPostingCard[]>();
      const secondRequest = createDeferred<JobPostingCard[]>();
      const freshJobs = [createJobCard({ id: 300, title: "정상 공고" })];

      mockedInvoke
        .mockReturnValueOnce(firstRequest.promise)
        .mockReturnValueOnce(secondRequest.promise);

      const p1 = useJobStore.getState().fetchJobs(10);
      const p2 = useJobStore.getState().fetchJobs(10);

      secondRequest.resolve(freshJobs);
      await p2;

      firstRequest.reject(new Error("늦게 도착한 이전 요청 오류"));
      await p1;

      expect(useJobStore.getState().jobs).toEqual(freshJobs);
      expect(useJobStore.getState().error).toBeNull();
      expect(useJobStore.getState().isLoading).toBe(false);
    });

    it("fetchJobs 실패 시 AppErrorResponse 메시지를 error에 기록하고 unhandled rejection을 던지지 않는다", async () => {
      const appError: AppErrorResponse = {
        code: "DB_ERROR_SELECT_FAILED",
        message: "공고 조회 쿼리 실행에 실패했습니다.",
        trace_id: "33333333-3333-4333-8333-333333333333",
      };
      mockedInvoke.mockRejectedValueOnce(appError);

      await expect(
        useJobStore.getState().fetchJobs(10),
      ).resolves.toBeUndefined();

      const state = useJobStore.getState();
      expect(state.error).toBe("공고 조회 쿼리 실행에 실패했습니다.");
      expect(state.isLoading).toBe(false);
    });

    it("필터 및 정렬 세터 변경 후 fetchJobs 호출 시 변경된 조건을 전달한다", async () => {
      useJobStore.getState().setPlatformFilter("JOBKOREA");
      useJobStore.getState().setStatusFilter("VIEWED");
      useJobStore.getState().setSortOrder("MATCH_SCORE_DESC");

      expect(useJobStore.getState().selectedPlatform).toBe("JOBKOREA");
      expect(useJobStore.getState().selectedStatus).toBe("VIEWED");
      expect(useJobStore.getState().selectedSort).toBe("MATCH_SCORE_DESC");

      mockedInvoke.mockResolvedValueOnce([]);
      await useJobStore.getState().fetchJobs(42);

      const [, payload] = mockedInvoke.mock.calls[0] as [
        string,
        Record<string, unknown>,
      ];
      expect(payload).toMatchObject({
        profile_id: 42,
        platform: "JOBKOREA",
        status: "VIEWED",
        order_by: "MATCH_SCORE_DESC",
      });
    });

    it("crawlJobs는 6개 필드를 가진 CrawlAndRankSummary를 반환하고 로딩 상태를 관리한다", async () => {
      const summary: CrawlAndRankSummary = {
        total_fetched: 84,
        filtered_count: 19,
        ranked_count: 65,
        detail_scraped: 20,
        inserted_count: 14,
        updated_count: 6,
      };
      mockedInvoke.mockResolvedValueOnce(summary);

      const result = await useJobStore.getState().crawlJobs(10);

      expect(result).toEqual(summary);
      expect(mockedInvoke.mock.calls[0]?.[0]).toBe("crawl_jobs");
      expect(mockedInvoke.mock.calls[0]?.[1]).toMatchObject({ profile_id: 10 });
      expect(useJobStore.getState().isLoading).toBe(false);
      expect(useJobStore.getState().error).toBeNull();

      const crawlErr: AppErrorResponse = {
        code: "CRAWL_ERROR_TIMEOUT",
        message: "크롤링 요청 시간이 초과되었습니다.",
        trace_id: "44444444-4444-4444-8444-444444444444",
      };
      mockedInvoke.mockRejectedValueOnce(crawlErr);

      await expect(useJobStore.getState().crawlJobs(10)).rejects.toBe(crawlErr);
      expect(useJobStore.getState().isLoading).toBe(false);
      expect(useJobStore.getState().error).toBe(
        "크롤링 요청 시간이 초과되었습니다.",
      );
    });

    it("openJobForApply는 activeJobId를 설정하고 NEW 상태 공고를 불변 방식으로 VIEWED로 전이한다", async () => {
      const job1 = createJobCard({ id: 1, status: "NEW" });
      const job2 = createJobCard({ id: 2, status: "APPLIED" });
      const initialJobs = [job1, job2];
      useJobStore.setState({ jobs: initialJobs });

      mockedInvoke.mockResolvedValueOnce(undefined);
      await useJobStore.getState().openJobForApply(1);

      expect(mockedInvoke.mock.calls[0]?.[0]).toBe("open_job_webview");
      expect(mockedInvoke.mock.calls[0]?.[1]).toMatchObject({
        job_id: 1,
        url: job1.detail_url,
        resume_title: null,
      });

      const nextState = useJobStore.getState();
      expect(nextState.activeJobId).toBe(1);
      expect(nextState.jobs).not.toBe(initialJobs);
      expect(nextState.jobs[0]).not.toBe(job1);
      expect(nextState.jobs[0]?.status).toBe("VIEWED");
      expect(nextState.jobs[1]).toBe(job2);
      expect(job1.status).toBe("NEW");
    });

    it("updateJobStatus는 공고 상태를 불변 갱신한다", async () => {
      const job1 = createJobCard({ id: 1, status: "NEW" });
      const job2 = createJobCard({ id: 2, status: "VIEWED" });
      useJobStore.setState({ jobs: [job1, job2] });

      mockedInvoke.mockResolvedValueOnce(undefined);
      await useJobStore.getState().updateJobStatus(1, "PASS");

      expect(mockedInvoke.mock.calls[0]?.[0]).toBe("update_job_status");
      expect(mockedInvoke.mock.calls[0]?.[1]).toMatchObject({
        job_id: 1,
        status: "PASS",
      });

      const nextJobs = useJobStore.getState().jobs;
      expect(nextJobs[0]?.status).toBe("PASS");
      expect(nextJobs[1]).toBe(job2);
      expect(job1.status).toBe("NEW");
    });

    it("onJobStatusChanged는 대상 공고를 APPLIED로 불변 갱신하고 일치하는 activeJobId를 해제한다", () => {
      const targetJob = createJobCard({ id: 77, status: "NEW" });
      const otherJob = createJobCard({ id: 78, status: "NEW" });
      const initialJobs = [targetJob, otherJob];
      useJobStore.setState({ jobs: initialJobs, activeJobId: 77 });

      useJobStore.getState().onJobStatusChanged(77, "APPLIED");

      const state = useJobStore.getState();
      expect(state.jobs).not.toBe(initialJobs);
      expect(state.jobs[0]).not.toBe(targetJob);
      expect(state.jobs[0]?.status).toBe("APPLIED");
      expect(state.jobs[1]).toBe(otherJob);
      expect(targetJob.status).toBe("NEW");
      expect(state.activeJobId).toBeNull();

      // 다른 공고 이벤트 수신 시 기존 activeJobId는 유지된다.
      useJobStore.setState({ activeJobId: 99 });
      useJobStore.getState().onJobStatusChanged(78, "APPLIED");
      expect(useJobStore.getState().jobs[1]?.status).toBe("APPLIED");
      expect(useJobStore.getState().activeJobId).toBe(99);
    });
  });

  describe("useProfileStore", () => {
    it("fetchProfiles는 activeProfileId가 null일 때 첫 번째 is_active 프로필(또는 첫 항목)을 자동 선택한다", async () => {
      const inactiveFirst = createProfile({
        id: 1,
        profile_name: "백엔드",
        is_active: false,
      });
      const activeSecond = createProfile({
        id: 2,
        profile_name: "프론트엔드",
        is_active: true,
      });
      mockedInvoke.mockResolvedValueOnce([inactiveFirst, activeSecond]);

      await useProfileStore.getState().fetchProfiles();

      expect(mockedInvoke.mock.calls[0]?.[0]).toBe("get_profiles");
      expect(useProfileStore.getState().profiles).toEqual([
        inactiveFirst,
        activeSecond,
      ]);
      expect(useProfileStore.getState().activeProfileId).toBe(2);
      expect(useProfileStore.getState().isLoading).toBe(false);

      // is_active 항목이 없으면 첫 번째 프로필을 선택하고, 이미 activeProfileId가 있으면 덮어쓰지 않는다.
      useProfileStore.setState({ activeProfileId: null });
      mockedInvoke.mockResolvedValueOnce([
        createProfile({ id: 5, is_active: false }),
        createProfile({ id: 6, is_active: false }),
      ]);
      await useProfileStore.getState().fetchProfiles();
      expect(useProfileStore.getState().activeProfileId).toBe(5);

      useProfileStore.getState().setActiveProfileId(99);
      mockedInvoke.mockResolvedValueOnce([activeSecond]);
      await useProfileStore.getState().fetchProfiles();
      expect(useProfileStore.getState().activeProfileId).toBe(99);
    });

    it("fetchProfiles 실패 시 정규화된 에러 메시지를 저장하고 예외를 던지지 않는다", async () => {
      mockedInvoke.mockRejectedValueOnce({
        code: "PROFILE_ERROR_LOAD",
        message: "프로필을 불러올 수 없습니다.",
        trace_id: "55555555-5555-4555-8555-555555555555",
      } satisfies AppErrorResponse);

      await expect(
        useProfileStore.getState().fetchProfiles(),
      ).resolves.toBeUndefined();

      expect(useProfileStore.getState().error).toBe(
        "프로필을 불러올 수 없습니다.",
      );
      expect(useProfileStore.getState().isLoading).toBe(false);
    });

    it("saveProfile은 신규 생성과 기존 수정 모두 불변 업서트로 반영한다", async () => {
      const createInput: SaveProfileInput = {
        id: null,
        profile_name: "풀스택",
        portfolio_url: "https://github.com/fullstack",
        tech_tags: ["TypeScript", "Rust"],
        search_keywords: ["풀스택 개발자"],
        saramin_resume_title: "기본 이력서",
        jobkorea_resume_title: null,
        incruit_resume_title: null,
      };
      const createdProfile = createProfile({
        id: 11,
        profile_name: "풀스택",
        tech_tags: ["TypeScript", "Rust"],
      });

      mockedInvoke.mockResolvedValueOnce(createdProfile);
      const savedCreated = await useProfileStore
        .getState()
        .saveProfile(createInput);

      expect(savedCreated).toEqual(createdProfile);
      expect(mockedInvoke.mock.calls[0]?.[0]).toBe("save_profile");
      expect(useProfileStore.getState().profiles).toEqual([createdProfile]);
      expect(useProfileStore.getState().activeProfileId).toBe(11);

      const updatedProfile = createProfile({
        id: 11,
        profile_name: "시니어 풀스택",
      });
      mockedInvoke.mockResolvedValueOnce(updatedProfile);
      const savedUpdated = await useProfileStore.getState().saveProfile({
        ...createInput,
        id: 11,
        profile_name: "시니어 풀스택",
      });

      expect(savedUpdated.profile_name).toBe("시니어 풀스택");
      expect(useProfileStore.getState().profiles).toHaveLength(1);
      expect(useProfileStore.getState().profiles[0]).toEqual(updatedProfile);
    });

    it("generateKeywords는 request 래퍼로 generate_search_keywords를 호출하고 recommendedKeywords를 바인딩한다", async () => {
      const returnedKeywords = [
        "프론트엔드 개발자",
        "React TypeScript",
        "웹 프론트엔드 엔지니어",
        "UI 개발자",
      ];
      mockedInvoke.mockResolvedValueOnce(returnedKeywords);

      const result = await useProfileStore
        .getState()
        .generateKeywords("프론트엔드", ["React", "TypeScript"]);

      expect(result).toEqual(returnedKeywords);
      expect(result.length).toBeGreaterThanOrEqual(3);
      expect(result.length).toBeLessThanOrEqual(5);

      const [cmd, payload] = mockedInvoke.mock.calls[0] as [
        string,
        Record<string, unknown>,
      ];
      expect(cmd).toBe("generate_search_keywords");
      expect(payload).toMatchObject({
        request: {
          profile_name: "프론트엔드",
          tech_tags: ["React", "TypeScript"],
        },
      });
      expect(payload.traceId).toMatch(UUID_V4_REGEX);

      expect(useProfileStore.getState().recommendedKeywords).toEqual(
        returnedKeywords,
      );
      expect(useProfileStore.getState().isGeneratingKeywords).toBe(false);

      mockedInvoke.mockRejectedValueOnce(new Error("Gemini 할당량 초과"));
      await expect(
        useProfileStore.getState().generateKeywords("프론트엔드", ["React"]),
      ).rejects.toThrow("Gemini 할당량 초과");
      expect(useProfileStore.getState().isGeneratingKeywords).toBe(false);
      expect(useProfileStore.getState().error).toBe("Gemini 할당량 초과");
    });
  });

  describe("useSettingsStore", () => {
    it("fetchSettings와 saveSettings가 설정 상태를 갱신하고 { settings } 페이로드를 전달한다", async () => {
      const loadedSettings: AppSettings = {
        id: 1,
        gemini_api_key: "AIza-test-key",
        blacklist_keywords: ["SI", "파견"],
        preferred_locations: ["서울", "판교"],
      };
      mockedInvoke.mockResolvedValueOnce(loadedSettings);

      await useSettingsStore.getState().fetchSettings();

      expect(mockedInvoke.mock.calls[0]?.[0]).toBe("get_settings");
      expect(useSettingsStore.getState().settings).toEqual(loadedSettings);
      expect(useSettingsStore.getState().isLoading).toBe(false);

      const updatedSettings: AppSettings = {
        ...loadedSettings,
        blacklist_keywords: ["SI", "파견", "야근필수"],
      };
      mockedInvoke.mockResolvedValueOnce(undefined);

      await useSettingsStore.getState().saveSettings(updatedSettings);

      const [saveCmd, savePayload] = mockedInvoke.mock.calls[1] as [
        string,
        Record<string, unknown>,
      ];
      expect(saveCmd).toBe("save_settings");
      expect(savePayload).toMatchObject({ settings: updatedSettings });
      expect(useSettingsStore.getState().settings).toEqual(updatedSettings);
      expect(useSettingsStore.getState().isSaving).toBe(false);
    });

    it("fetchSettings 및 saveSettings 실패 시 [object Object] 없이 오류 메시지를 정규화한다", async () => {
      mockedInvoke.mockRejectedValueOnce({ unexpected: true });

      await expect(
        useSettingsStore.getState().fetchSettings(),
      ).resolves.toBeUndefined();

      const fetchErr = useSettingsStore.getState().error;
      expect(fetchErr).toBe("전역 설정 조회에 실패했습니다.");
      expect(fetchErr).not.toContain("[object Object]");
      expect(useSettingsStore.getState().isLoading).toBe(false);

      const unknownSaveErr = { detail: { code: 500 } };
      mockedInvoke.mockRejectedValueOnce(unknownSaveErr);

      await expect(
        useSettingsStore.getState().saveSettings({
          gemini_api_key: null,
          blacklist_keywords: [],
          preferred_locations: [],
        }),
      ).rejects.toBe(unknownSaveErr);

      const saveErr = useSettingsStore.getState().error;
      expect(saveErr).toBe("전역 설정 저장에 실패했습니다.");
      expect(saveErr).not.toContain("[object Object]");
      expect(useSettingsStore.getState().isSaving).toBe(false);
    });
  });
});
