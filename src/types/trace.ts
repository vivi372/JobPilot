/**
 * 요청 단위 분산 추적을 위한 UUID v4 문자열 식별자 타입.
 */
export type TraceId = string;

/**
 * 단일 IPC 호출의 추적 컨텍스트 메타데이터.
 */
export interface TraceContext {
  /** 요청에 바인딩된 고유 `x-trace-id` 값 */
  traceId: TraceId;
  /** 요청이 시작된 ISO 8601 타임스탬프 */
  invokedAt: string;
}

/**
 * `loggedInvoke` 래퍼 호출 시 동작을 제어하는 선택적 옵션.
 */
export interface LoggedInvokeOptions {
  /** 외부에서 명시적으로 전달할 Trace ID (미지정 시 자동 생성) */
  traceId?: TraceId;
  /** 브라우저 개발자 도구 콘솔 그룹 로깅 생략 여부 */
  silent?: boolean;
}

/**
 * 백엔드 상태 점검 커맨드(`health_check`)의 응답 페이로드 타입.
 */
export interface HealthStatus {
  /** 백엔드 서비스 가동 상태 문자열(예: `"ok"`) */
  status: string;
  /** 백엔드에서 최종 바인딩되어 반환된 `x-trace-id` 값 */
  trace_id: TraceId;
}

/**
 * `loggedInvoke` 성공 시 개발자 도구 콘솔 그룹에 기록되는 IPC 호출 로그 객체 타입.
 */
export interface IpcCallLog {
  /** 호출된 Tauri 백엔드 커맨드 이름 */
  cmd: string;
  /** 요청에 자동 주입되거나 전달된 UUID v4 추적 식별자 */
  trace_id: TraceId;
  /** 백엔드 커맨드로 전달된 최종 인자 페이로드 */
  args: Record<string, unknown>;
  /** 백엔드 커맨드 실행 후 직렬화되어 반환된 결과 데이터 */
  result: unknown;
  /** IPC 왕복 호출에 소요된 시간(밀리초) */
  duration_ms: number;
}

/**
 * `loggedInvoke` 실패 시 개발자 도구 콘솔 그룹에 기록되는 IPC 에러 로그 객체 타입.
 */
export interface IpcErrorLog {
  /** 호출에 실패한 Tauri 백엔드 커맨드 이름 */
  cmd: string;
  /** 실패 요청에 바인딩된 UUID v4 추적 식별자 */
  trace_id: TraceId;
  /** 실패 요청 시 백엔드로 전달된 최종 인자 페이로드 */
  args: Record<string, unknown>;
  /** 백엔드 `AppErrorResponse` 또는 런타임 예외 객체 */
  error: unknown;
  /** 실패 응답 반환까지 소요된 시간(밀리초) */
  duration_ms: number;
}

/**
 * Tauri 푸시 이벤트 수신 시 실행되는 제네릭 콜백 핸들러 함수 타입.
 */
export type TauriEventHandler<T> = (payload: T) => void;
