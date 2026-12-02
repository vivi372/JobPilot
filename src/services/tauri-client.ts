import { invoke } from "@tauri-apps/api/core";
import type {
  AppErrorResponse,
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
 * `x-trace-id` 자동 주입과 콘솔 그룹 로깅이 적용된 Tauri IPC 호출 인터셉터.
 *
 * - 목적: 모든 Tauri 커맨드 호출에 `traceId`를 일관되게 전파하고, 개발자 도구 콘솔에 요청/응답/에러 및 소요 시간을 접힘 그룹으로 기록한다.
 * - 입력:
 *   - `command`: 호출할 Rust `#[tauri::command]` 커맨드 이름
 *   - `args`: 커맨드에 전달할 인자 객체 (선택)
 *   - `options`: 외부 `traceId` 지정 및 콘솔 로깅 억제(`silent`) 설정 (선택)
 * - 반환값: Rust 커맨드가 직렬화해 반환하는 제네릭 타입 `T`의 프로미스
 * - 에러: IPC 호출 실패 시 백엔드의 `AppErrorResponse` 또는 런타임 오류를 콘솔에 기록한 뒤 원본 예외를 그대로 다시 던진다.
 */
export async function loggedInvoke<T>(
  command: string,
  args?: Record<string, unknown>,
  options?: LoggedInvokeOptions,
): Promise<T> {
  // 옵션의 traceId -> 인자의 traceId -> 신규 UUID 발급 순으로 추적 식별자를 결정한다.
  const optionTraceId = options?.traceId?.trim();
  const argTraceId =
    typeof args?.traceId === "string" ? args.traceId.trim() : "";
  const traceId: TraceId = optionTraceId || argTraceId || generateTraceId();

  // Tauri v2는 Rust 인자 `trace_id`를 JS 페이로드 키 `traceId`로 매핑하므로 동일 키로 주입한다.
  const payload: Record<string, unknown> = {
    ...(args ?? {}),
    traceId,
  };

  const startedAt = performance.now();

  try {
    const response = await invoke<T>(command, payload);
    const elapsedMs = Number((performance.now() - startedAt).toFixed(2));

    if (!options?.silent) {
      console.groupCollapsed(
        `[IPC 성공] ${command} (traceId: ${traceId}, ${elapsedMs}ms)`,
      );
      console.log("요청 파라미터:", payload);
      console.log("추적 식별자(traceId):", traceId);
      console.log("응답 데이터:", response);
      console.log("소요 시간(ms):", elapsedMs);
      console.groupEnd();
    }

    return response;
  } catch (error: unknown) {
    const elapsedMs = Number((performance.now() - startedAt).toFixed(2));
    const errorPayload = error as AppErrorResponse | unknown;

    if (!options?.silent) {
      console.groupCollapsed(
        `[IPC 실패] ${command} (traceId: ${traceId}, ${elapsedMs}ms)`,
      );
      console.log("요청 파라미터:", payload);
      console.log("추적 식별자(traceId):", traceId);
      console.error("에러 페이로드:", errorPayload);
      console.log("소요 시간(ms):", elapsedMs);
      console.groupEnd();
    }

    // 호출부(훅 또는 스토어)가 UX 태그별 분기를 수행할 수 있도록 원본 에러를 재전파한다.
    throw error;
  }
}
