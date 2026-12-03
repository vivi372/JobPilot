import { invoke } from "@tauri-apps/api/core";
import type {
  AppErrorResponse,
  IpcCallLog,
  IpcErrorLog,
  LoggedInvokeOptions,
  TraceId,
} from "../types";

/**
 * 분산 추적용 UUID v4 형식의 Trace ID를 생성한다.
 *
 * - 목적: 프론트엔드 IPC 요청의 시작점마다 고유한 `x-trace-id` 식별자를 발급한다.
 * - 입력: 없음
 * - 반환값: 하이픈이 포함된 36자리 UUID v4 문자열(`TraceId`)
 * - 에러: 별도의 예외를 발생시키지 않으며, `crypto.randomUUID` 미지원 환경에서는 `crypto.getRandomValues` 기반 RFC 4122 v4 폴백을 사용한다.
 */
export function generateTraceId(): TraceId {
  // 최신 Web Crypto API가 제공되는 환경에서는 표준 randomUUID를 우선 사용한다.
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return crypto.randomUUID();
  }

  // randomUUID가 없는 구형 WebView 환경을 대비해 getRandomValues로 RFC 4122 v4 바이트를 조립한다.
  if (
    typeof crypto !== "undefined" &&
    typeof crypto.getRandomValues === "function"
  ) {
    const bytes = new Uint8Array(16);
    crypto.getRandomValues(bytes);
    // 버전 비트(4)와 변종 비트(10xx)를 RFC 4122 규격에 맞게 마스킹한다.
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;

    const hex = Array.from(bytes, (byte) =>
      byte.toString(16).padStart(2, "0"),
    ).join("");
    return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
  }

  // 암호학적 난수 생성기조차 없는 비정상 런타임에서의 최후 폴백 UUID 형식 생성
  return "xxxxxxxx-xxxx-4xxx-yxxx-xxxxxxxxxxxx".replace(/[xy]/g, (char) => {
    const rand = Math.floor(Math.random() * 16);
    const value = char === "x" ? rand : (rand & 0x3) | 0x8;
    return value.toString(16);
  });
}

/**
 * IPC 또는 런타임 예외 객체를 사용자 친화적인 문자열 메시지로 정규화한다.
 *
 * - 목적: 백엔드 `AppErrorResponse`, JS `Error`, 문자열 예외 등을 일관되게 파싱하여 `"[object Object]"` 노출을 방지한다.
 * - 입력:
 *   - `error`: `catch` 블록에서 포착한 알 수 없는 예외 객체
 *   - `fallback`: 메시지 추출 실패 시 대신 반환할 기본 안내 문구 (선택)
 * - 반환값: 공백이 아닌 정규화된 한글 또는 원문 오류 메시지 문자열
 * - 에러: 별도의 예외를 발생시키지 않는다.
 */
export function extractErrorMessage(
  error: unknown,
  fallback = "요청 처리 중 알 수 없는 오류가 발생했습니다.",
): string {
  if (typeof error === "string") {
    const trimmed = error.trim();
    if (trimmed.length > 0) {
      return trimmed;
    }
  }

  if (error instanceof Error) {
    const trimmed = error.message.trim();
    if (trimmed.length > 0) {
      return trimmed;
    }
  }

  if (typeof error === "object" && error !== null && "message" in error) {
    const candidate = (error as { message?: unknown }).message;
    if (typeof candidate === "string") {
      const trimmed = candidate.trim();
      if (trimmed.length > 0) {
        return trimmed;
      }
    }
  }

  return fallback;
}

/**
 * `x-trace-id` 자동 주입과 콘솔 그룹 로깅이 적용된 Tauri IPC 호출 인터셉터.
 *
 * - 목적: 모든 Tauri 커맨드 호출에 UUID v4 `trace_id`와 `traceId`를 일관되게 전파하고, 개발자 도구 콘솔에 호출 정보(`cmd`, `trace_id`, `args`, `result`/`error`, `duration_ms`)를 접힘 그룹으로 기록한다.
 * - 입력:
 *   - `command`: 호출할 Rust `#[tauri::command]` 커맨드 이름
 *   - `args`: 커맨드에 전달할 제네릭 인자 객체 (선택)
 *   - `options`: 외부 `traceId` 지정 및 콘솔 로깅 억제(`silent`) 설정 (선택)
 * - 반환값: Rust 커맨드가 직렬화해 반환하는 제네릭 타입 `T`의 프로미스
 * - 에러: IPC 호출 실패 시 백엔드의 `AppErrorResponse` 또는 런타임 오류를 콘솔 에러 그룹으로 기록한 뒤 원본 예외를 그대로 다시 던진다.
 */
export async function loggedInvoke<
  T,
  A extends object = Record<string, unknown>,
>(
  command: string,
  args?: A,
  options?: LoggedInvokeOptions,
): Promise<T> {
  const rawRecord = args ? (args as Record<string, unknown>) : undefined;

  // 옵션 traceId -> 인자 traceId -> 인자 trace_id -> 신규 UUID v4 발급 순으로 유효한(공백 제외) 추적 식별자를 결정한다.
  const optionTraceId =
    typeof options?.traceId === "string" ? options.traceId.trim() : "";
  const argCamelTraceId =
    typeof rawRecord?.traceId === "string" ? rawRecord.traceId.trim() : "";
  const argSnakeTraceId =
    typeof rawRecord?.trace_id === "string" ? rawRecord.trace_id.trim() : "";
  const traceId: TraceId =
    optionTraceId || argCamelTraceId || argSnakeTraceId || generateTraceId();

  // Tauri v2 Rust 인자 매핑(`traceId`)과 IPC 추적 계약(`trace_id`)을 모두 만족하도록 양쪽 키를 주입한다.
  const payload: Record<string, unknown> = {
    ...(rawRecord ?? {}),
    traceId,
    trace_id: traceId,
  };

  const startedAt = performance.now();

  try {
    const response = await invoke<T>(command, payload);
    const elapsedMs = Number((performance.now() - startedAt).toFixed(2));

    if (!options?.silent) {
      const callLog: IpcCallLog = {
        cmd: command,
        trace_id: traceId,
        args: payload,
        result: response,
        duration_ms: elapsedMs,
      };
      console.groupCollapsed(
        `[IPC 성공] ${command} (trace_id: ${traceId}, ${elapsedMs}ms)`,
      );
      try {
        console.log(callLog);
      } finally {
        console.groupEnd();
      }
    }

    return response;
  } catch (error: unknown) {
    const elapsedMs = Number((performance.now() - startedAt).toFixed(2));
    const errorPayload = error as AppErrorResponse | unknown;

    if (!options?.silent) {
      const errorLog: IpcErrorLog = {
        cmd: command,
        trace_id: traceId,
        args: payload,
        error: errorPayload,
        duration_ms: elapsedMs,
      };
      console.groupCollapsed(
        `[IPC 실패] ${command} (trace_id: ${traceId}, ${elapsedMs}ms)`,
      );
      try {
        console.error(errorLog);
      } finally {
        console.groupEnd();
      }
    }

    // 호출부(훅 또는 스토어)가 UX 태그별 분기 및 상태 처리를 수행할 수 있도록 원본 에러를 재전파한다.
    throw error;
  }
}
