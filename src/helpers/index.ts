/**
 * 도메인 헬퍼 계층 통합 배럴 재내보내기 모듈.
 * - 공고 표시·포맷팅·안전성 검증 순수 헬퍼 함수를 외부 컴포넌트에 노출한다.
 */
export {
  evaluateBlacklistSafety,
  formatDeadlineDisplay,
  getDisplayRrfScore,
  getMappedResumeTitle,
  getPlatformBadgeClass,
  getRemoteWorkLabel,
  getRrfBadgeStyleClass,
  isSafeHttpUrl,
  PLATFORM_FILTER_OPTIONS,
  PLATFORM_LABELS,
  SORT_OPTIONS,
} from "./jobDisplay";
