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
