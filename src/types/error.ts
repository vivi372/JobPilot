/**
 * 백엔드 공통 에러 코드의 도메인 접두사 열거형 타입.
 * - `SYSTEM`: 애플리케이션 초기화, 입출력 등 시스템 전반 오류
 * - `DB`: SQLite 연결 및 쿼리 실행 오류
 * - `CRAWL`: 채용 사이트 HTTP 요청 및 HTML 파싱 오류
 * - `PROFILE`: 사용자 직무 프로필 관리 오류
 * - `JOB`: 채용 공고 관리 오류
 * - `AUTH`: 세션 및 외부 연동 인증 오류
 * - `FILTER`: 1차 하드 룰 필터링 처리 오류
 * - `RANK`: RRF 앙상블 랭킹 및 매칭 점수 산출 오류
 * - `LLM`: Gemini API 연동 검색어 추천 오류
 * - `SESSION`: Active Job 지원 세션 추적 및 상태 반영 오류
 * - `AXUM`: 로컬 Axum HTTP 서버 바인딩 및 요청 처리 오류
 */
export type AppDomain =
  | "SYSTEM"
  | "DB"
  | "CRAWL"
  | "PROFILE"
  | "JOB"
  | "AUTH"
  | "FILTER"
  | "RANK"
  | "LLM"
  | "SESSION"
  | "AXUM";

/**
 * 프론트엔드 UI 분기 처리를 위한 UX 태그 열거형 타입.
 * - `FIELD`: 폼 입력 필드 하단 에러 바인딩
 * - `INFO`: 정보 안내 토스트 알림
 * - `WARN`: 경고 토스트 알림
 * - `ERROR`: 오류 토스트 알림
 * - `ALERT`: 단일 확인 모달 알림
 * - `CONFIRM`: 확인/취소 선택형 모달
 * - `FATAL`: 재시도 버튼이 포함된 치명적 오류 모달
 */
export type UxTag =
  | "FIELD"
  | "INFO"
  | "WARN"
  | "ERROR"
  | "ALERT"
  | "CONFIRM"
  | "FATAL";

/**
 * Rust 백엔드(`AppErrorResponse`)가 직렬화하여 반환하는 공통 에러 응답 계약.
 */
export interface AppErrorResponse {
  /** `[도메인]_[UX태그]_[상세원인]` 형식의 표준 에러 코드 */
  code: string;
  /** 사용자에게 노출할 한글 안내 메시지 */
  message: string;
  /** 요청 추적 및 로그 역추적을 위한 `x-trace-id` 식별자 */
  trace_id: string;
}
