/**
 * 프론트엔드 전역에서 참조하는 공통 타입 배럴 재내보내기 모듈.
 * - 런타임 코드를 포함하지 않으며 순수 타입 선언만 노출한다.
 */
export type { AppDomain, AppErrorResponse, UxTag } from "./error";
export type {
  HealthStatus,
  LoggedInvokeOptions,
  TraceContext,
  TraceId,
} from "./trace";
