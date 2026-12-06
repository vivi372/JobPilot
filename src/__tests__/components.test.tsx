/**
 * Task 09 모듈화 UI 컴포넌트 및 Zustand 스토어 통합 블랙박스 인수 테스트 스위트.
 *
 * - `SPEC.md` §6.1 Test Matrix 5대 시나리오 및 가드레일(R1~R3)을 실제 `<App />` 마운트 환경에서 검증한다.
 * - `@testing-library/jest-dom`이 설치되어 있지 않으므로 표준 Vitest 및 DOM API 단언을 사용한다.
 */
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { listen, type EventCallback } from "@tauri-apps/api/event";
import App from "../App";
import { useJobStore, useProfileStore, useSettingsStore } from "../store";
import type {
  AppSettings,
  JobPostingCard,
  JobProfile,
  JobSortOrder,
  JobStatusChangedPayload,
} from "../types";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(),
}));

const mockedInvoke = vi.mocked(invoke);
const mockedListen = vi.mocked(listen);

/**
 * 테스트용 채용 공고 DTO 픽스처를 생성한다.
 */
function createJobFixture(
  overrides: Partial<JobPostingCard> = {},
): JobPostingCard {
  return {
    id: 101,
    platform: "SARAMIN",
    external_id: "saramin-101",
    profile_id: 1,
    company_name: "잡파일럿테크",
    title: "시니어 백엔드 엔지니어 (Rust / TypeScript)",
    detail_url: "https://example.com/jobs/101",
    deadline: "2026-12-31",
    applicants_count: 14,
    is_remote: 2,
    location: "서울 강남구",
    tech_tags: ["Rust", "TypeScript", "SQLite"],
    rrf_score: 0.94,
    match_score: 92,
    status: "NEW",
    ...overrides,
  };
}

/**
 * 테스트용 직무 프로필 DTO 픽스처를 생성한다.
 */
function createProfileFixture(overrides: Partial<JobProfile> = {}): JobProfile {
  return {
    id: 1,
    profile_name: "백엔드",
    portfolio_url: "https://github.com/jobpilot/backend-portfolio",
    tech_tags: ["Rust", "TypeScript", "PostgreSQL"],
    search_keywords: ["백엔드 개발자", "Rust 엔지니어"],
    blacklist_keywords: ["파견", "국비"],
    saramin_resume_title: "사람인 백엔드 이력서",
    jobkorea_resume_title: "잡코리아 백엔드 이력서",
    incruit_resume_title: "인크루트 백엔드 이력서",
    requires_tech_stack: true,
    is_active: true,
    ...overrides,
  };
}

/**
 * 테스트용 앱 전역 설정 DTO 픽스처를 생성한다.
 */
function createSettingsFixture(
  overrides: Partial<AppSettings> = {},
): AppSettings {
  return {
    id: 1,
    gemini_api_key: "AIzaSyExistingSecretKey12345",
    blacklist_keywords: ["파견", "국비"],
    preferred_locations: ["서울", "판교"],
    ...overrides,
  };
}

/**
 * 비동기 로딩 상태 검증을 위한 수동 제어 Deferred 프로미스를 생성한다.
 */
function createDeferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

/**
 * Tauri IPC 목 라우터를 설정하고 각 커맨드 호출 이력을 반환한다.
 */
interface MockIpcContext {
  profiles: JobProfile[];
  settings: AppSettings;
  jobs: JobPostingCard[];
  getJobPostingsPayloads: Array<Record<string, unknown>>;
  getJobPostingsQueue: Array<Promise<JobPostingCard[]> | JobPostingCard[]>;
  openJobForApplyPayloads: Array<Record<string, unknown>>;
  updateJobStatusPayloads: Array<Record<string, unknown>>;
  saveSettingsPayloads: Array<Record<string, unknown>>;
  generateKeywordsQueue: Array<Promise<string[]> | string[]>;
  capturedStatusListeners: Array<EventCallback<JobStatusChangedPayload>>;
  eventListeners: Map<string, Array<EventCallback<unknown>>>;
}

function setupMockIpc(
  initial: Partial<{
    profiles: JobProfile[];
    settings: AppSettings;
    jobs: JobPostingCard[];
  }> = {},
): MockIpcContext {
  const ctx: MockIpcContext = {
    profiles: initial.profiles ?? [
      createProfileFixture({ id: 1, profile_name: "백엔드", is_active: true }),
      createProfileFixture({
        id: 2,
        profile_name: "프론트엔드",
        portfolio_url: "https://github.com/jobpilot/frontend-portfolio",
        tech_tags: ["React", "TypeScript"],
        search_keywords: ["프론트엔드 개발자"],
        saramin_resume_title: "사람인 프론트엔드 이력서",
        jobkorea_resume_title: "잡코리아 프론트엔드 이력서",
        incruit_resume_title: null,
        is_active: false,
      }),
    ],
    settings: initial.settings ?? createSettingsFixture(),
    jobs: initial.jobs ?? [
      createJobFixture({
        id: 101,
        platform: "SARAMIN",
        profile_id: 1,
        company_name: "잡파일럿테크",
        title: "시니어 백엔드 엔지니어",
        is_remote: 2,
        match_score: 92,
        status: "NEW",
      }),
      createJobFixture({
        id: 102,
        platform: "JOBKOREA",
        profile_id: 1,
        company_name: "에어로랩스",
        title: "플랫폼 서버 개발자",
        is_remote: 1,
        match_score: 81,
        rrf_score: 0.81,
        status: "NEW",
      }),
    ],
    getJobPostingsPayloads: [],
    getJobPostingsQueue: [],
    openJobForApplyPayloads: [],
    updateJobStatusPayloads: [],
    saveSettingsPayloads: [],
    generateKeywordsQueue: [],
    capturedStatusListeners: [],
    eventListeners: new Map(),
  };

  mockedListen.mockImplementation(async (eventName, callback) => {
    const existing = ctx.eventListeners.get(eventName) ?? [];
    existing.push(callback as EventCallback<unknown>);
    ctx.eventListeners.set(eventName, existing);
    if (eventName === "job-status-changed") {
      ctx.capturedStatusListeners.push(
        callback as EventCallback<JobStatusChangedPayload>,
      );
    }
    return vi.fn();
  });

  mockedInvoke.mockImplementation(async (command, rawArgs) => {
    const args = (rawArgs ?? {}) as Record<string, unknown>;

    switch (command) {
      case "get_profiles":
        return ctx.profiles;

      case "get_settings":
        return ctx.settings;

      case "get_job_postings": {
        ctx.getJobPostingsPayloads.push(args);
        const queued = ctx.getJobPostingsQueue.shift();
        if (queued) {
          return queued;
        }
        const platform = args.platform as string | undefined;
        return ctx.jobs.filter((job) => {
          if (platform && platform !== "ALL" && job.platform !== platform) {
            return false;
          }
          return true;
        });
      }

      case "open_job_webview": {
        ctx.openJobForApplyPayloads.push(args);
        return undefined;
      }

      case "open_social_auth_webview":
      case "unlink_social_session":
      case "update_webview_bounds":
      case "close_webview": {
        return undefined;
      }

      case "update_job_status": {
        ctx.updateJobStatusPayloads.push(args);
        const jobId = args.job_id as number;
        const nextStatus = args.status as JobPostingCard["status"];
        ctx.jobs = ctx.jobs.map((job) =>
          job.id === jobId ? { ...job, status: nextStatus } : job,
        );
        return undefined;
      }

      case "generate_search_keywords": {
        const queued = ctx.generateKeywordsQueue.shift();
        if (queued) {
          return queued;
        }
        return ["Rust 백엔드", "시스템 서버 개발", "분산처리 엔지니어"];
      }

      case "recommend_blacklist_keywords": {
        return ["단순유지보수", "전산OP", "데이터라벨링", "국비지원", "상주파견"];
      }

      case "delete_profile": {
        const targetId = args.profile_id as number;
        ctx.profiles = ctx.profiles.filter((p) => p.id !== targetId);
        return undefined;
      }

      case "save_profile": {
        const input = (args.profile ?? args) as Record<string, unknown>;
        const savedProfile = createProfileFixture({
          id: (input.id as number | null) ?? 99,
          profile_name: String(input.profile_name ?? "새 프로필"),
          portfolio_url: "",
          tech_tags: (input.tech_tags as string[] | undefined) ?? [],
          search_keywords: (input.search_keywords as string[] | undefined) ?? [],
          blacklist_keywords:
            (input.blacklist_keywords as string[] | undefined) ?? [],
          requires_tech_stack: true,
          is_active: (input.is_active as boolean | undefined) ?? true,
        });
        ctx.profiles = ctx.profiles.some((p) => p.id === savedProfile.id)
          ? ctx.profiles.map((p) => (p.id === savedProfile.id ? savedProfile : p))
          : [...ctx.profiles, savedProfile];
        return {
          profile: savedProfile,
          expansion: {
            job_title: savedProfile.profile_name,
            queries: savedProfile.search_keywords,
            requires_tech_stack: true,
            recommended_blacklists: ["단순유지보수", "전산OP"],
            reason: "테스트 직무 분석 결과",
          },
        };
      }

      case "save_settings": {
        ctx.saveSettingsPayloads.push(args);
        return undefined;
      }

      default:
        throw new Error(`예상치 못한 IPC 커맨드 호출: ${command}`);
    }
  });

  return ctx;
}

describe("Task 09 UI 컴포넌트 통합 인수 테스트 (Test Matrix)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    // loggedInvoke 콘솔 그룹 로그가 테스트 출력을 오염시키지 않도록 억제한다.
    vi.spyOn(console, "groupCollapsed").mockImplementation(() => undefined);
    vi.spyOn(console, "groupEnd").mockImplementation(() => undefined);
    vi.spyOn(console, "log").mockImplementation(() => undefined);
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    vi.spyOn(console, "warn").mockImplementation(() => undefined);

    // 매 테스트 시작 전 3개 Zustand 스토어를 초기 상태로 초기화한다.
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
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("Scenario 1: <App /> 마운트 시 로고 이미지, 직무 탭, 플랫폼 필터, 5종 정렬 드롭다운, 공고 카드가 오류 없이 렌더링된다", async () => {
    setupMockIpc();

    const { container } = render(<App />);

    // 초기 비동기 IPC 조회가 완료되어 공고 카드가 화면에 표시될 때까지 대기한다.
    await waitFor(() => {
      expect(screen.getByText("시니어 백엔드 엔지니어")).not.toBeNull();
    });

    // 1) 정적 브랜드 로고 이미지(`logo.png`)가 인라인 SVG 대신 `<img>`로 렌더링되는지 검증한다.
    const logoImage = screen.getByAltText("JobPilot 로고") as HTMLImageElement;
    expect(logoImage.tagName).toBe("IMG");
    expect(logoImage.getAttribute("src") ?? "").toContain("logo");

    // 2) 직무 프로필 탭(`백엔드`, `프론트엔드`) 렌더링 검증
    const profileNav = screen.getByRole("navigation", { name: "직무 프로필 탭" });
    expect(within(profileNav).getByRole("button", { name: /백엔드/ })).not.toBeNull();
    expect(
      within(profileNav).getByRole("button", { name: /프론트엔드/ }),
    ).not.toBeNull();

    // 3) 플랫폼 필터 칩(`전체`, `사람인`, `잡코리아`) 렌더링 검증 (인크루트 제외)
    const platformGroup = screen.getByRole("group", {
      name: "채용 플랫폼 필터",
    });
    for (const label of ["전체", "사람인", "잡코리아"]) {
      expect(within(platformGroup).getByRole("button", { name: label })).not.toBeNull();
    }
    expect(within(platformGroup).queryByRole("button", { name: "인크루트" })).toBeNull();

    // 4) 5종 정렬 커스텀 드롭다운 옵션 검증
    const sortButton = screen.getByLabelText("공고 정렬 기준");
    fireEvent.click(sortButton);
    const listbox = screen.getByRole("listbox", { name: "공고 정렬 옵션 목록" });
    const optionValues = Array.from(
      within(listbox).getAllByRole("option"),
    ).map((opt) => opt.getAttribute("data-value"));
    expect(optionValues).toEqual([
      "RRF_DESC",
      "MATCH_SCORE_DESC",
      "CREATED_AT_DESC",
      "DEADLINE_ASC",
    ]);
    fireEvent.click(sortButton);

    // 5) 공고 카드 목록 렌더링 검증
    const cards = container.querySelectorAll("article[data-job-id]");
    expect(cards.length).toBe(2);
    expect(screen.getByText("잡파일럿테크")).not.toBeNull();
    expect(screen.getByText("에어로랩스")).not.toBeNull();
  });

  it("Scenario 2: 플랫폼 필터 칩 클릭 및 5종 정렬 드롭다운 변경 시 Zustand 스토어 상태와 get_job_postings IPC 페이로드가 동기화된다", async () => {
    const ctx = setupMockIpc();

    render(<App />);

    await waitFor(() => {
      expect(screen.getByText("시니어 백엔드 엔지니어")).not.toBeNull();
    });

    // 플랫폼 필터 칩(`사람인`) 클릭 -> `selectedPlatform === "SARAMIN"` 및 IPC 페이로드 검증
    const platformGroup = screen.getByRole("group", {
      name: "채용 플랫폼 필터",
    });
    fireEvent.click(within(platformGroup).getByRole("button", { name: "사람인" }));

    expect(useJobStore.getState().selectedPlatform).toBe("SARAMIN");

    await waitFor(() => {
      const hasSaraminQuery = ctx.getJobPostingsPayloads.some(
        (payload) => payload.platform === "SARAMIN",
      );
      expect(hasSaraminQuery).toBe(true);
    });

    // 5종 정렬 기준을 순차적으로 변경하여 모두 스토어 상태 및 `order_by` IPC 인자에 반영되는지 검증한다.
    const sortButton = screen.getByLabelText("공고 정렬 기준");
    const sortSequence: JobSortOrder[] = [
      "MATCH_SCORE_DESC",
      "CREATED_AT_DESC",
      "DEADLINE_ASC",
      "RRF_DESC",
    ];

    for (const sortOrder of sortSequence) {
      fireEvent.click(sortButton);
      const listbox = screen.getByRole("listbox", {
        name: "공고 정렬 옵션 목록",
      });
      const targetOption = within(listbox)
        .getAllByRole("option")
        .find((opt) => opt.getAttribute("data-value") === sortOrder);
      expect(targetOption).toBeDefined();
      fireEvent.click(targetOption!);
      expect(useJobStore.getState().selectedSort).toBe(sortOrder);

      await waitFor(() => {
        const latestPayload =
          ctx.getJobPostingsPayloads[ctx.getJobPostingsPayloads.length - 1];
        expect(latestPayload?.order_by).toBe(sortOrder);
        expect(latestPayload?.platform).toBe("SARAMIN");
      });
    }
  });

  it("Scenario 3: 카드 클릭으로 아코디언이 펼쳐지고 [공고 열기 & 지원] -> VIEWED 전이 및 [패스] -> Undo 토스트 복원이 동작한다", async () => {
    const ctx = setupMockIpc();
    const writeTextMock = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText: writeTextMock },
    });

    const { container } = render(<App />);

    await waitFor(() => {
      expect(screen.getByText("시니어 백엔드 엔지니어")).not.toBeNull();
    });

    const targetCard = container.querySelector(
      'article[data-job-id="101"]',
    ) as HTMLElement;
    expect(targetCard).not.toBeNull();

    // 1) 접힌 카드 클릭 시 JobAccordion이 펼쳐져 공고 요약과 매핑 이력서가 노출되고 포트폴리오 복사 UI는 제거되었다.
    fireEvent.click(targetCard);

    expect(within(targetCard).getByText(/공고 요약 & 필터링 진단/)).not.toBeNull();
    expect(within(targetCard).getByText(/"사람인 백엔드 이력서"/)).not.toBeNull();
    expect(within(targetCard).queryByText("포트폴리오 링크")).toBeNull();
    expect(writeTextMock).not.toHaveBeenCalled();

    // 2) [공고 열기 & 지원] 클릭 -> `open_job_for_apply` IPC 호출 및 카드 상태가 `VIEWED`(`border-blue-500/50`)로 전이된다.
    const applyButton = within(targetCard).getByRole("button", {
      name: /공고 열기 & 지원/,
    });
    await act(async () => {
      fireEvent.click(applyButton);
    });

    await waitFor(() => {
      expect(ctx.openJobForApplyPayloads).toHaveLength(1);
    });
    expect(ctx.openJobForApplyPayloads[0]).toMatchObject({ job_id: 101 });

    let updatedTargetCard = targetCard;
    await waitFor(() => {
      updatedTargetCard = container.querySelector(
        'article[data-job-id="101"]',
      ) as HTMLElement;
      expect(updatedTargetCard).not.toBeNull();
      expect(updatedTargetCard.getAttribute("data-job-status")).toBe("VIEWED");
      expect(updatedTargetCard.className).toContain("border-blue-500/50");
      expect(within(updatedTargetCard).getByText("검토 중")).not.toBeNull();
    });

    // 3) [패스] 클릭 -> `update_job_status` (`PASS`) 호출, 카드 즉시 숨김, 하단 Undo 토스트 표시 후 [되돌리기]로 복원된다.
    const passButton = within(updatedTargetCard).getByRole("button", {
      name: "패스",
    });
    await act(async () => {
      fireEvent.click(passButton);
    });

    expect(ctx.updateJobStatusPayloads[0]).toMatchObject({
      job_id: 101,
      status: "PASS",
    });

    await waitFor(() => {
      expect(container.querySelector('article[data-job-id="101"]')).toBeNull();
    });

    const undoToast = screen.getByRole("status");
    expect(undoToast.textContent).toContain("잡파일럿테크");
    expect(undoToast.textContent).toContain("공고를 목록에서 숨겼습니다.");

    const undoButton = within(undoToast).getByRole("button", {
      name: "되돌리기",
    });
    await act(async () => {
      fireEvent.click(undoButton);
    });

    // 패스 직전 상태가 VIEWED였으므로 되돌리기 시 VIEWED로 복원되어야 한다.
    expect(ctx.updateJobStatusPayloads[1]).toMatchObject({
      job_id: 101,
      status: "VIEWED",
    });

    await waitFor(() => {
      const restoredCard = container.querySelector(
        'article[data-job-id="101"]',
      ) as HTMLElement | null;
      expect(restoredCard).not.toBeNull();
      expect(restoredCard?.getAttribute("data-job-status")).toBe("VIEWED");
    });
  });

  it("Scenario 4: job-status-changed 실시간 이벤트 수신 시 리로드 없이 APPLIED 뱃지·반투명·RRF 뱃지·원격근무 칩이 즉시 반영되고 패스 버튼이 제거된다", async () => {
    const ctx = setupMockIpc();

    const { container } = render(<App />);

    await waitFor(() => {
      expect(screen.getByText("시니어 백엔드 엔지니어")).not.toBeNull();
      expect(ctx.capturedStatusListeners.length).toBe(1);
    });

    // 백엔드/브라우저 확장에서 발생한 실시간 입사지원 완료 이벤트를 송신한다.
    act(() => {
      ctx.capturedStatusListeners[0]?.({
        event: "job-status-changed",
        id: 700,
        payload: { job_id: 101, new_status: "APPLIED" },
      });
    });

    await waitFor(() => {
      const updatedCard = container.querySelector(
        'article[data-job-id="101"]',
      ) as HTMLElement | null;
      expect(updatedCard).not.toBeNull();
      expect(updatedCard?.getAttribute("data-job-status")).toBe("APPLIED");
      expect(updatedCard?.className).toContain("opacity-60");
    });

    const appliedCard = container.querySelector(
      'article[data-job-id="101"]',
    ) as HTMLElement;
    const htmlSnapshot = appliedCard.outerHTML;

    // 필수 시각 요소(`지원 완료 ✔`, RRF 점수 뱃지 클래스, 원격근무 칩) 및 `[패스]` 숨김 여부를 검증한다.
    expect(within(appliedCard).getByText("지원 완료 ✔")).not.toBeNull();
    expect(within(appliedCard).getByText("풀재택")).not.toBeNull();
    expect(within(appliedCard).queryByRole("button", { name: "패스" })).toBeNull();
    expect(htmlSnapshot).toContain("bg-emerald-500/20 text-emerald-400");
    expect(htmlSnapshot).toContain("opacity-60");
  });

  it("Scenario 5: 설정 드로어 열기, AI 검색어 추천 로딩/칩 추가·삭제, Gemini API Key 마스킹 토글·연결 테스트·블랙리스트 및 [설정 저장]이 연동된다", async () => {
    const ctx = setupMockIpc();
    const deferredKeywords = createDeferred<string[]>();
    ctx.generateKeywordsQueue.push(deferredKeywords.promise);

    render(<App />);

    await waitFor(() => {
      expect(screen.getByText("시니어 백엔드 엔지니어")).not.toBeNull();
    });

    // 1) 상단 헤더의 [설정] 버튼 클릭 -> SettingsDrawer 열림 검증
    fireEvent.click(screen.getByRole("button", { name: "설정" }));

    const drawer = screen.getByRole("dialog", { name: "JobPilot 환경 설정" });
    expect(drawer).not.toBeNull();

    // 2) 직무 프로필 탭에서 [AI 검색어 추천] 클릭 -> 비동기 대기 중 로딩 문구 노출 확인
    const aiRecommendBtn = within(drawer).getByRole("button", {
      name: /AI 검색어 추천/,
    });
    fireEvent.click(aiRecommendBtn);

    await waitFor(() => {
      expect(within(drawer).getByText("LLM 분석 중...")).not.toBeNull();
    });

    // LLM 추천 응답 도착 시 칩 리스트 반영, x 버튼 삭제, 수동 입력 추가 동작을 검증한다.
    await act(async () => {
      deferredKeywords.resolve(["Rust 서버", "비동기 백엔드", "Actix-web"]);
      await Promise.resolve();
    });

    await waitFor(() => {
      expect(within(drawer).getByText("Rust 서버")).not.toBeNull();
      expect(within(drawer).getByText("비동기 백엔드")).not.toBeNull();
      expect(within(drawer).getByText("Actix-web")).not.toBeNull();
    });

    // 추천된 키워드 중 하나를 삭제(`x`)하면 활성 검색어 칩에서 즉시 제거된다.
    fireEvent.click(
      within(drawer).getByRole("button", { name: "Actix-web 검색어 삭제" }),
    );
    expect(
      within(drawer).queryByRole("button", { name: "Actix-web 검색어 삭제" }),
    ).toBeNull();

    // 수동 검색어 입력 후 [추가] 버튼 클릭으로 새 칩이 추가되는지 확인한다.
    const keywordInput = within(drawer).getByPlaceholderText(
      /수집 검색어 직접 추가/,
    ) as HTMLInputElement;
    fireEvent.change(keywordInput, { target: { value: "Axum 엔지니어" } });
    const keywordAddBtn =
      keywordInput.parentElement?.querySelector("button") ?? null;
    expect(keywordAddBtn).not.toBeNull();
    fireEvent.click(keywordAddBtn as HTMLButtonElement);
    expect(within(drawer).getByText("Axum 엔지니어")).not.toBeNull();

    // 3) 시스템 설정 탭 전환 -> Gemini API Key 마스킹(`type="password"`), 눈 토글, 연결 테스트, 블랙리스트, [설정 저장] 검증
    fireEvent.click(within(drawer).getByRole("tab", { name: "시스템 설정" }));

    const apiKeyInput = within(drawer).getByPlaceholderText(
      "AIzaSy...",
    ) as HTMLInputElement;
    expect(apiKeyInput.type).toBe("password");

    const toggleEyeBtn = within(drawer).getByRole("button", {
      name: "API 키 보기",
    });
    fireEvent.click(toggleEyeBtn);
    expect(apiKeyInput.type).toBe("text");

    fireEvent.click(
      within(drawer).getByRole("button", { name: "API 키 숨기기" }),
    );
    expect(apiKeyInput.type).toBe("password");

    // 새 API Key 입력 후 [연결 테스트] 실행 -> 형식 검증 피드백 확인
    fireEvent.change(apiKeyInput, {
      target: { value: "AIzaSyUpdatedGeminiKey987654" },
    });
    fireEvent.click(within(drawer).getByRole("button", { name: "연결 테스트" }));

    expect(within(drawer).getByText("검증 중...")).not.toBeNull();
    await waitFor(() => {
      expect(
        within(drawer).getByText(/API Key 형식 검증 완료/),
      ).not.toBeNull();
    });

    // [설정 저장] 클릭 -> `save_settings` IPC가 변경된 페이로드로 호출되는지 확인 (전역 기피어 UI는 프로필별로 이동됨)
    expect(within(drawer).queryByPlaceholderText(/기피 키워드 추가 입력/)).toBeNull();

    await act(async () => {
      fireEvent.click(
        within(drawer).getByRole("button", { name: "설정 저장" }),
      );
    });

    expect(ctx.saveSettingsPayloads).toHaveLength(1);
    expect(ctx.saveSettingsPayloads[0]).toMatchObject({
      settings: {
        id: 1,
        gemini_api_key: "AIzaSyUpdatedGeminiKey987654",
        preferred_locations: ["서울", "판교"],
      },
    });
    expect(
      within(drawer).getByText(/시스템 설정이 SQLite app_settings에 저장되었습니다/),
    ).not.toBeNull();
  });

  it("Regression: 플랫폼 전체 복귀 및 프로필 탭 전환 대기/실패 중에도 이전 stale 공고 수로 profileCounts가 오염되지 않는다", async () => {
    const ctx = setupMockIpc();

    render(<App />);

    // 1) Profile 1(백엔드)이 2건(SARAMIN + JOBKOREA)으로 초기 로드되고, Profile 2(프론트엔드)는 미조회(배지 생략) 상태여야 한다.
    await waitFor(() => {
      expect(screen.getByText("시니어 백엔드 엔지니어")).not.toBeNull();
      expect(screen.getByText("플랫폼 서버 개발자")).not.toBeNull();
    });

    const profileNav = screen.getByRole("navigation", { name: "직무 프로필 탭" });
    const backendTab = within(profileNav).getByRole("button", { name: /백엔드/ });
    const frontendTab = within(profileNav).getByRole("button", {
      name: /프론트엔드/,
    });

    expect(backendTab.textContent).toBe("백엔드2");
    expect(frontendTab.textContent).toBe("프론트엔드");

    // 2) [사람인] 필터 클릭 -> 1건만 표시되지만 백엔드 탭 배지는 여전히 "백엔드2"를 유지해야 한다.
    const platformGroup = screen.getByRole("group", {
      name: "채용 플랫폼 필터",
    });
    fireEvent.click(within(platformGroup).getByRole("button", { name: "사람인" }));

    await waitFor(() => {
      expect(screen.queryByText("플랫폼 서버 개발자")).toBeNull();
    });
    expect(backendTab.textContent).toBe("백엔드2");

    // 3) [전체] 필터 복귀 시 get_job_postings가 pending 상태인 동안에도 stale 1건으로 덮어쓰지 않고 "백엔드2"를 유지해야 한다.
    const deferredAll = createDeferred<JobPostingCard[]>();
    ctx.getJobPostingsQueue.push(deferredAll.promise);

    fireEvent.click(within(platformGroup).getByRole("button", { name: "전체" }));

    await waitFor(() => {
      expect(useJobStore.getState().selectedPlatform).toBe("ALL");
      expect(useJobStore.getState().isLoading).toBe(true);
    });
    expect(backendTab.textContent).toBe("백엔드2");

    await act(async () => {
      deferredAll.resolve([...ctx.jobs]);
      await Promise.resolve();
    });

    await waitFor(() => {
      expect(useJobStore.getState().isLoading).toBe(false);
      expect(screen.getByText("플랫폼 서버 개발자")).not.toBeNull();
    });
    expect(backendTab.textContent).toBe("백엔드2");

    // 4) Profile 2(프론트엔드) 탭 전환 시 get_job_postings가 pending 상태인 동안에도 Profile 1의 2건이 누출("프론트엔드2")되지 않아야 한다.
    const deferredProfile2 = createDeferred<JobPostingCard[]>();
    ctx.getJobPostingsQueue.push(deferredProfile2.promise);

    fireEvent.click(frontendTab);

    await waitFor(() => {
      expect(useProfileStore.getState().activeProfileId).toBe(2);
      expect(useJobStore.getState().isLoading).toBe(true);
    });
    expect(frontendTab.textContent).toBe("프론트엔드");
    expect(backendTab.textContent).toBe("백엔드2");

    // 5) Profile 2 조회가 실패(reject)하더라도 프론트엔드 탭은 배지 미표시("프론트엔드")를 유지하고 오류 토스트가 노출되어야 한다.
    await act(async () => {
      deferredProfile2.reject({
        code: "DB_ERROR_LOAD",
        message: "프론트엔드 공고 조회에 실패했습니다.",
        trace_id: "88888888-8888-4888-8888-888888888888",
      });
      await Promise.resolve();
    });

    await waitFor(() => {
      expect(useJobStore.getState().isLoading).toBe(false);
      const alertToast = screen.getByRole("alert");
      expect(alertToast.textContent).toContain(
        "프론트엔드 공고 조회에 실패했습니다.",
      );
    });

    expect(frontendTab.textContent).toBe("프론트엔드");
    expect(backendTab.textContent).toBe("백엔드2");
  });

  it("Scenario 6: 프로필 복제 시 저장 없이 새 폼만 프리필되고, AI 검색어 추천 재실행 시 기존 검색어를 초기화하고 새 셋으로 교체한다", async () => {
    const ctx = setupMockIpc();
    ctx.generateKeywordsQueue.push(["첫번째 키워드", "두번째 키워드", "세번째 키워드"]);
    ctx.generateKeywordsQueue.push(["새 키워드 A", "새 키워드 B", "새 키워드 C"]);

    render(<App />);

    await waitFor(() => {
      expect(screen.getByText("시니어 백엔드 엔지니어")).not.toBeNull();
    });

    fireEvent.click(screen.getByRole("button", { name: "설정" }));
    const drawer = screen.getByRole("dialog", { name: "JobPilot 환경 설정" });

    // 1) 기존 프로필 복제 버튼 클릭 -> save_profile IPC 호출 없이 새 프로필 생성 폼으로 프리필된다.
    const saveCallsBeforeDuplicate = mockedInvoke.mock.calls.filter(
      ([cmd]) => cmd === "save_profile",
    ).length;

    fireEvent.click(
      within(drawer).getByRole("button", { name: "백엔드 프로필 복제" }),
    );

    expect(within(drawer).getByText("새 직무 프로필 생성")).not.toBeNull();
    const nameInput = within(drawer).getByLabelText(
      /직무명/,
    ) as HTMLInputElement;
    expect(nameInput.value).toBe("백엔드 (복사본)");

    // 포트폴리오 웹사이트 URL 입력창이 제거되었는지 확인하고, 프로필별 기피어 편집이 동작하는지 검증한다.
    expect(within(drawer).queryByLabelText(/포트폴리오 웹사이트 URL/)).toBeNull();

    fireEvent.click(
      within(drawer).getByRole("button", { name: "국비 블랙리스트 삭제" }),
    );
    expect(within(drawer).queryByText("국비")).toBeNull();

    const profileBlacklistInput = within(drawer).getByPlaceholderText(
      /기피 키워드 추가 입력/,
    ) as HTMLInputElement;
    fireEvent.change(profileBlacklistInput, { target: { value: "야근필수" } });
    const profileBlacklistAddBtn =
      profileBlacklistInput.parentElement?.querySelector("button") ?? null;
    expect(profileBlacklistAddBtn).not.toBeNull();
    fireEvent.click(profileBlacklistAddBtn as HTMLButtonElement);
    expect(within(drawer).getByText("야근필수")).not.toBeNull();

    const saveCallsAfterDuplicate = mockedInvoke.mock.calls.filter(
      ([cmd]) => cmd === "save_profile",
    ).length;
    expect(saveCallsAfterDuplicate).toBe(saveCallsBeforeDuplicate);

    // 2) AI 검색어 추천 1차 실행 -> 기존 검색어 칩을 초기화하고 1차 추천 3개만 표시한다.
    const aiBtn = within(drawer).getByRole("button", {
      name: /AI 검색어 추천/,
    });
    fireEvent.click(aiBtn);

    await waitFor(() => {
      expect(within(drawer).getByText("첫번째 키워드")).not.toBeNull();
    });
    expect(
      within(drawer).queryByRole("button", { name: "백엔드 검색어 삭제" }),
    ).toBeNull();

    // 3) AI 검색어 추천 2차 재실행 -> 1차 키워드가 누적되지 않고 2차 키워드로 완전히 교체된다.
    fireEvent.click(aiBtn);

    await waitFor(() => {
      expect(within(drawer).getByText("새 키워드 A")).not.toBeNull();
    });
    expect(within(drawer).queryByText("첫번째 키워드")).toBeNull();
    expect(within(drawer).queryByText("두번째 키워드")).toBeNull();
    expect(within(drawer).getByText("새 키워드 B")).not.toBeNull();
    expect(within(drawer).getByText("새 키워드 C")).not.toBeNull();
  });

  it("Scenario 7 (Task 10): 공고 카드에서 지원자 수가 제거되고, 기술 스택 일괄 붙여넣기 및 AI 기피어 추천 칩 추가가 동작한다", async () => {
    setupMockIpc();

    const { container } = render(<App />);

    await waitFor(() => {
      expect(screen.getByText("시니어 백엔드 엔지니어")).not.toBeNull();
    });

    // 1) 공고 카드에 '명 지원' 텍스트가 노출되지 않는다.
    expect(container.textContent).not.toContain("명 지원");

    // 2) 설정 드로어 열기 -> 기술 스택 입력란에 쉼표 구분 문자열 일괄 붙여넣기 검증
    fireEvent.click(screen.getByRole("button", { name: "설정" }));
    const drawer = screen.getByRole("dialog", { name: "JobPilot 환경 설정" });

    const techInput = within(drawer).getByPlaceholderText(/일괄 붙여넣기 가능/);
    fireEvent.paste(techInput, {
      clipboardData: {
        getData: () => "React, TypeScript, Next.js",
      },
    });

    await waitFor(() => {
      expect(within(drawer).getByText("React")).not.toBeNull();
      expect(within(drawer).getByText("TypeScript")).not.toBeNull();
      expect(within(drawer).getByText("Next.js")).not.toBeNull();
    });

    // 3) [프로필 저장] 후 AI 맞춤 기피어 추천 카드가 노출되지 않으며, [AI 기피어 추천] 버튼 클릭 시 해당 프로필 전용 추천 칩이 표시된다.
    await act(async () => {
      fireEvent.click(
        within(drawer).getByRole("button", { name: "프로필 저장" }),
      );
    });
    expect(within(drawer).queryByTestId("blacklist-recommend-card")).toBeNull();

    // 4) 직무 프로필 구분 뱃지, [AI 기피어 추천] 칩 추가, [프로필 삭제] 2단계 확인이 동작한다.
    expect(within(drawer).getByText("개발·기술 직무")).not.toBeNull();

    await act(async () => {
      fireEvent.click(
        within(drawer).getByRole("button", { name: /AI 기피어 추천/ }),
      );
    });
    await waitFor(() => {
      expect(within(drawer).getByText("단순유지보수")).not.toBeNull();
    });

    await act(async () => {
      fireEvent.click(
        within(drawer).getByRole("button", { name: /단순유지보수/ }),
      );
    });
    expect(
      within(drawer).getByRole("button", { name: "단순유지보수 블랙리스트 삭제" }),
    ).not.toBeNull();

    fireEvent.click(within(drawer).getByRole("button", { name: "프로필 삭제" }));
    await act(async () => {
      fireEvent.click(within(drawer).getByRole("button", { name: "삭제 확인" }));
    });
    await waitFor(() => {
      expect(within(drawer).getByText(/직무 프로필이 삭제되었습니다/)).not.toBeNull();
    });
  });

  it("Scenario 8 (Task 11 & 12): 소셜 세션 연동 팝업 호출, app://session-linked 실시간 뱃지 갱신, 연동 해제 및 app://job-applied 반영이 동작한다", async () => {
    const ctx = setupMockIpc();

    const { container } = render(<App />);

    await waitFor(() => {
      expect(screen.getByText("시니어 백엔드 엔지니어")).not.toBeNull();
    });

    // 1) 설정 드로어 -> 시스템 설정 탭에서 [카카오로 세션 연동] 클릭
    fireEvent.click(screen.getByRole("button", { name: "설정" }));
    const drawer = screen.getByRole("dialog", { name: "JobPilot 환경 설정" });
    fireEvent.click(within(drawer).getByRole("tab", { name: "시스템 설정" }));

    fireEvent.click(
      within(drawer).getByRole("button", { name: /카카오로 세션 연동/ }),
    );

    await waitFor(() => {
      expect(
        mockedInvoke.mock.calls.some(
          ([cmd, args]) =>
            cmd === "open_social_auth_webview" &&
            (args as { provider?: string })?.provider === "KAKAO",
        ),
      ).toBe(true);
    });

    // 2) app://session-linked 이벤트 수신 시 완료 뱃지 실시간 렌더링
    const sessionListeners = ctx.eventListeners.get("app://session-linked") ?? [];
    expect(sessionListeners.length).toBeGreaterThan(0);
    act(() => {
      for (const listener of sessionListeners) {
        listener({
          event: "app://session-linked",
          id: 901,
          payload: { provider: "KAKAO" },
        });
      }
    });

    await waitFor(() => {
      expect(
        within(drawer).getByText("카카오 계정 세션 설정 완료 (30일 유지)"),
      ).not.toBeNull();
    });

    // 3) [연동 해제] 클릭 시 NONE 상태로 복구
    fireEvent.click(within(drawer).getByRole("button", { name: /연동 해제/ }));

    await waitFor(() => {
      expect(
        within(drawer).getByRole("button", { name: /카카오로 세션 연동/ }),
      ).not.toBeNull();
    });

    // 4) app://job-applied 네이티브 이벤트 수신 시 메인 피드 카드가 즉시 APPLIED로 갱신된다.
    const appliedListeners = ctx.eventListeners.get("app://job-applied") ?? [];
    expect(appliedListeners.length).toBeGreaterThan(0);
    act(() => {
      for (const listener of appliedListeners) {
        listener({
          event: "app://job-applied",
          id: 902,
          payload: { jobId: 101 },
        });
      }
    });

    await waitFor(() => {
      expect(
        useJobStore.getState().jobs.find((job) => job.id === 101)?.status,
      ).toBe("APPLIED");
    });

    await waitFor(() => {
      const targetCard = container.querySelector(
        'article[data-job-id="101"]',
      ) as HTMLElement | null;
      expect(targetCard).not.toBeNull();
      expect(targetCard?.getAttribute("data-job-status")).toBe("APPLIED");
    });
  });

  it("Scenario 9 (Task 14): 비개발 직무 단독 시 전역 기술스택 카드가 은닉되고, 개발 직무 포함 시 노출되며 RRF 용어가 적합도로 추상화된다", async () => {
    setupMockIpc({
      profiles: [
        createProfileFixture({
          id: 10,
          profile_name: "콘텐츠 마케터",
          tech_tags: [],
          search_keywords: ["콘텐츠 마케터", "디지털 마케팅"],
          requires_tech_stack: false,
          is_active: true,
        }),
      ],
    });

    const { container } = render(<App />);

    await waitFor(() => {
      expect(screen.getByText("시니어 백엔드 엔지니어")).not.toBeNull();
    });

    // 1) 공고 카드에 RRF 대신 적합도 뱃지/높음 라벨이 표시된다.
    expect(container.textContent).toContain("적합도 92%");
    expect(container.textContent).toContain("적합도 높음");
    expect(container.textContent).not.toContain("RRF 92");

    // 2) 비개발 직무만 활성화된 상태에서는 전역 역량/툴 입력 카드가 DOM에 존재하지 않는다.
    fireEvent.click(screen.getByRole("button", { name: "설정" }));
    const drawer = screen.getByRole("dialog", { name: "JobPilot 환경 설정" });
    expect(within(drawer).queryByTestId("global-skill-section")).toBeNull();
    expect(within(drawer).queryByText(/보유 전문 역량 및 활용 툴/)).toBeNull();
  });
});
