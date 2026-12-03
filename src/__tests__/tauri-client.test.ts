import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import {
  extractErrorMessage,
  generateTraceId,
  loggedInvoke,
} from "../services/tauri-client";
import type {
  AppErrorResponse,
  GetJobPostingsParams,
  IpcCallLog,
  IpcErrorLog,
  JobPostingCard,
} from "../types";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

const UUID_V4_REGEX =
  /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;

const mockedInvoke = vi.mocked(invoke);

describe("tauri-client", () => {
  let groupCollapsedSpy: ReturnType<typeof vi.spyOn>;
  let groupEndSpy: ReturnType<typeof vi.spyOn>;
  let logSpy: ReturnType<typeof vi.spyOn>;
  let errorSpy: ReturnType<typeof vi.spyOn>;

  beforeEach(() => {
    vi.clearAllMocks();
    groupCollapsedSpy = vi
      .spyOn(console, "groupCollapsed")
      .mockImplementation(() => undefined);
    groupEndSpy = vi
      .spyOn(console, "groupEnd")
      .mockImplementation(() => undefined);
    logSpy = vi.spyOn(console, "log").mockImplementation(() => undefined);
    errorSpy = vi.spyOn(console, "error").mockImplementation(() => undefined);
  });

  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  describe("generateTraceId", () => {
    it("유효한 UUID v4 형식의 고유 문자열을 생성한다", () => {
      const id1 = generateTraceId();
      const id2 = generateTraceId();

      expect(id1).toMatch(UUID_V4_REGEX);
      expect(id2).toMatch(UUID_V4_REGEX);
      expect(id1).not.toBe(id2);
    });

    it("randomUUID가 없는 환경에서도 getRandomValues 폴백으로 유효한 UUID v4를 생성한다", () => {
      vi.stubGlobal("crypto", {
        getRandomValues: (arr: Uint8Array) => {
          for (let i = 0; i < arr.length; i += 1) {
            arr[i] = (i * 17 + 5) & 0xff;
          }
          return arr;
        },
      });

      const fallbackId = generateTraceId();
      expect(fallbackId).toMatch(UUID_V4_REGEX);
    });

    it("crypto 전역 객체가 없는 비정상 런타임에서도 UUID v4 형식 폴백을 생성한다", () => {
      vi.stubGlobal("crypto", undefined);

      const fallbackId = generateTraceId();
      expect(fallbackId).toMatch(UUID_V4_REGEX);
    });
  });

  describe("loggedInvoke", () => {
    it("get_job_postings 호출 시 traceId/trace_id를 자동 주입하고 콘솔 그룹으로 IpcCallLog를 기록한다", async () => {
      const params: GetJobPostingsParams = {
        profile_id: 1,
        platform: "ALL",
        status: "ALL",
        order_by: "RRF_DESC",
      };
      const mockCards: JobPostingCard[] = [
        {
          id: 101,
          platform: "SARAMIN",
          external_id: "saramin-101",
          profile_id: 1,
          company_name: "테스트테크",
          title: "프론트엔드 엔지니어",
          detail_url: "https://example.com/jobs/101",
          deadline: "2026-12-31",
          applicants_count: 12,
          is_remote: 1,
          location: "서울 강남구",
          tech_tags: ["TypeScript", "React"],
          rrf_score: 0.92,
          match_score: 88,
          status: "NEW",
        },
      ];

      mockedInvoke.mockResolvedValueOnce(mockCards);

      const result = await loggedInvoke<JobPostingCard[], GetJobPostingsParams>(
        "get_job_postings",
        params,
      );

      expect(result).toEqual(mockCards);
      expect(mockedInvoke).toHaveBeenCalledTimes(1);

      const [calledCmd, calledPayload] = mockedInvoke.mock.calls[0] as [
        string,
        Record<string, unknown>,
      ];
      expect(calledCmd).toBe("get_job_postings");
      expect(calledPayload.profile_id).toBe(1);
      expect(calledPayload.platform).toBe("ALL");
      expect(calledPayload.status).toBe("ALL");
      expect(calledPayload.order_by).toBe("RRF_DESC");
      expect(typeof calledPayload.traceId).toBe("string");
      expect(typeof calledPayload.trace_id).toBe("string");
      expect(calledPayload.traceId).toMatch(UUID_V4_REGEX);
      expect(calledPayload.trace_id).toBe(calledPayload.traceId);

      expect(groupCollapsedSpy).toHaveBeenCalledTimes(1);
      expect(groupCollapsedSpy.mock.calls[0]?.[0]).toContain(
        "get_job_postings",
      );
      expect(groupCollapsedSpy.mock.calls[0]?.[0]).toContain(
        String(calledPayload.trace_id),
      );

      expect(logSpy).toHaveBeenCalledTimes(1);
      const loggedEntry = logSpy.mock.calls[0]?.[0] as IpcCallLog;
      expect(loggedEntry).toMatchObject({
        cmd: "get_job_postings",
        trace_id: calledPayload.trace_id,
        args: calledPayload,
        result: mockCards,
      });
      expect(typeof loggedEntry.duration_ms).toBe("number");
      expect(loggedEntry.duration_ms).toBeGreaterThanOrEqual(0);
      expect(groupEndSpy).toHaveBeenCalledTimes(1);
      expect(errorSpy).not.toHaveBeenCalled();
    });

    it("options.traceId, args.traceId, args.trace_id 우선순위와 공백 트림 및 빈 문자열 폴백을 준수한다", async () => {
      mockedInvoke.mockResolvedValue({ ok: true });

      // 1) options.traceId가 최우선이며 앞뒤 공백이 제거된다.
      await loggedInvoke(
        "get_profiles",
        {
          traceId: "  arg-camel-id  ",
          trace_id: "  arg-snake-id  ",
        },
        { traceId: "  opt-trace-id  " },
      );
      expect(mockedInvoke.mock.calls[0]?.[1]).toEqual({
        traceId: "opt-trace-id",
        trace_id: "opt-trace-id",
      });

      // 2) options.traceId가 공백이면 args.traceId를 트림하여 사용한다.
      await loggedInvoke(
        "get_profiles",
        {
          traceId: "  arg-camel-id  ",
          trace_id: "  arg-snake-id  ",
        },
        { traceId: "   " },
      );
      expect(mockedInvoke.mock.calls[1]?.[1]).toEqual({
        traceId: "arg-camel-id",
        trace_id: "arg-camel-id",
      });

      // 3) options.traceId와 args.traceId가 공백이면 args.trace_id를 트림하여 사용한다.
      await loggedInvoke(
        "get_profiles",
        {
          traceId: "   ",
          trace_id: "  arg-snake-id  ",
        },
        { traceId: "" },
      );
      expect(mockedInvoke.mock.calls[2]?.[1]).toEqual({
        traceId: "arg-snake-id",
        trace_id: "arg-snake-id",
      });

      // 4) 모두 빈 문자열/공백이면 신규 UUID v4로 폴백한다.
      await loggedInvoke(
        "get_profiles",
        {
          traceId: "   ",
          trace_id: "\t\n",
        },
        { traceId: "  " },
      );
      const fallbackPayload = mockedInvoke.mock.calls[3]?.[1] as Record<
        string,
        unknown
      >;
      expect(fallbackPayload.traceId).toMatch(UUID_V4_REGEX);
      expect(fallbackPayload.trace_id).toBe(fallbackPayload.traceId);
    });

    it("인자 없이 호출해도 traceId와 trace_id가 포함된 페이로드를 전달한다", async () => {
      mockedInvoke.mockResolvedValueOnce({ status: "ok", trace_id: "x" });

      await loggedInvoke("health_check");

      const payload = mockedInvoke.mock.calls[0]?.[1] as Record<
        string,
        unknown
      >;
      expect(payload.traceId).toMatch(UUID_V4_REGEX);
      expect(payload.trace_id).toBe(payload.traceId);
    });

    it("silent: true 옵션 시 콘솔 로깅은 생략하고 traceId/trace_id 주입은 유지한다", async () => {
      mockedInvoke.mockResolvedValueOnce([]);

      await loggedInvoke(
        "get_profiles",
        { include_inactive: false },
        { silent: true },
      );

      const payload = mockedInvoke.mock.calls[0]?.[1] as Record<
        string,
        unknown
      >;
      expect(payload.include_inactive).toBe(false);
      expect(payload.traceId).toMatch(UUID_V4_REGEX);
      expect(payload.trace_id).toBe(payload.traceId);

      expect(groupCollapsedSpy).not.toHaveBeenCalled();
      expect(logSpy).not.toHaveBeenCalled();
      expect(errorSpy).not.toHaveBeenCalled();
      expect(groupEndSpy).not.toHaveBeenCalled();

      const silentErr = new Error("silent failure");
      mockedInvoke.mockRejectedValueOnce(silentErr);

      await expect(
        loggedInvoke("get_profiles", undefined, { silent: true }),
      ).rejects.toBe(silentErr);

      expect(groupCollapsedSpy).not.toHaveBeenCalled();
      expect(logSpy).not.toHaveBeenCalled();
      expect(errorSpy).not.toHaveBeenCalled();
      expect(groupEndSpy).not.toHaveBeenCalled();
    });

    it("IPC 호출 실패 시 trace_id가 포함된 IpcErrorLog를 console.error로 기록하고 원본 에러를 다시 던진다", async () => {
      const appError: AppErrorResponse = {
        code: "DB_ERROR_QUERY_FAILED",
        message: "공고 목록 조회 중 데이터베이스 오류가 발생했습니다.",
        trace_id: "11111111-1111-4111-8111-111111111111",
      };
      mockedInvoke.mockRejectedValueOnce(appError);

      await expect(
        loggedInvoke(
          "get_job_postings",
          { profile_id: 7 },
          { traceId: "11111111-1111-4111-8111-111111111111" },
        ),
      ).rejects.toBe(appError);

      expect(groupCollapsedSpy).toHaveBeenCalledTimes(1);
      expect(errorSpy).toHaveBeenCalledTimes(1);
      const loggedError = errorSpy.mock.calls[0]?.[0] as IpcErrorLog;
      expect(loggedError).toMatchObject({
        cmd: "get_job_postings",
        trace_id: "11111111-1111-4111-8111-111111111111",
        args: {
          profile_id: 7,
          traceId: "11111111-1111-4111-8111-111111111111",
          trace_id: "11111111-1111-4111-8111-111111111111",
        },
        error: appError,
      });
      expect(typeof loggedError.duration_ms).toBe("number");
      expect(groupEndSpy).toHaveBeenCalledTimes(1);
      expect(logSpy).not.toHaveBeenCalled();
    });

    it("콘솔 로깅 스파이가 예외를 던져도 성공/실패 경로 모두에서 console.groupEnd를 항상 호출한다", async () => {
      logSpy.mockImplementationOnce(() => {
        throw new Error("console.log failed");
      });
      mockedInvoke.mockResolvedValueOnce("ok");

      await expect(loggedInvoke("health_check")).rejects.toThrow(
        "console.log failed",
      );
      expect(groupEndSpy.mock.calls.length).toBeGreaterThanOrEqual(1);
      expect(groupEndSpy).toHaveBeenCalledTimes(
        groupCollapsedSpy.mock.calls.length,
      );

      groupCollapsedSpy.mockClear();
      groupEndSpy.mockClear();

      errorSpy.mockImplementationOnce(() => {
        throw new Error("console.error failed");
      });
      mockedInvoke.mockRejectedValueOnce(new Error("original ipc error"));

      await expect(loggedInvoke("health_check")).rejects.toThrow(
        "console.error failed",
      );
      expect(groupCollapsedSpy).toHaveBeenCalledTimes(1);
      expect(groupEndSpy).toHaveBeenCalledTimes(1);
    });
  });

  describe("extractErrorMessage", () => {
    it("AppErrorResponse, Error, 비어있지 않은 string을 정규화한다", () => {
      const appErr: AppErrorResponse = {
        code: "LLM_WARN_EMPTY",
        message: "  검색어 생성 결과가 비어 있습니다.  ",
        trace_id: "22222222-2222-4222-8222-222222222222",
      };
      expect(extractErrorMessage(appErr)).toBe(
        "검색어 생성 결과가 비어 있습니다.",
      );
      expect(extractErrorMessage(new Error("  네트워크 시간 초과  "))).toBe(
        "네트워크 시간 초과",
      );
      expect(extractErrorMessage("  직접 전달된 문자열 오류  ")).toBe(
        "직접 전달된 문자열 오류",
      );
    });

    it("알 수 없거나 비어있는 값에 대해 [object Object] 없이 폴백 메시지를 반환한다", () => {
      const defaultFallback = "요청 처리 중 알 수 없는 오류가 발생했습니다.";

      expect(extractErrorMessage("")).toBe(defaultFallback);
      expect(extractErrorMessage("   ")).toBe(defaultFallback);
      expect(extractErrorMessage(new Error("   "))).toBe(defaultFallback);
      expect(extractErrorMessage({ message: "  " })).toBe(defaultFallback);
      expect(extractErrorMessage({ message: 123 })).toBe(defaultFallback);
      expect(extractErrorMessage({ code: "ERR_ONLY" })).toBe(defaultFallback);
      expect(extractErrorMessage(null)).toBe(defaultFallback);
      expect(extractErrorMessage(undefined)).toBe(defaultFallback);
      expect(extractErrorMessage(500)).toBe(defaultFallback);

      const customResult = extractErrorMessage(
        { unexpected: true },
        "커스텀 폴백",
      );
      expect(customResult).toBe("커스텀 폴백");
      expect(customResult).not.toContain("[object Object]");
    });
  });
});
