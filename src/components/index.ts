/**
 * JobPilot UI 컴포넌트 및 속성 타입의 통합 배럴 재내보내기 모듈.
 *
 * - 목적: 공용(common), 레이아웃(layout), 공고 피드(jobs), 설정 드로어(settings) 계층의 모든 컴포넌트와 Props 인터페이스를 단일 진입점으로 노출한다.
 * - 제약: 도메인 DTO는 `src/types`에서만 관리하며, 본 모듈에서는 UI 컴포넌트 및 UI 전용 Props 타입만 재내보낸다.
 */

export {
  Badge,
  JobStatusBadge,
  PlatformBadge,
  RemoteWorkBadge,
  RrfScoreBadge,
} from "./common/Badge";
export type {
  BadgeProps,
  BadgeVariant,
  JobStatusBadgeProps,
  PlatformBadgeProps,
  RemoteWorkBadgeProps,
  RrfScoreBadgeProps,
} from "./common/Badge";

export { EmptyState } from "./common/EmptyState";
export type { EmptyStateProps } from "./common/EmptyState";

export { Header } from "./layout/Header";
export type { HeaderProps } from "./layout/Header";

export { MainLayout } from "./layout/MainLayout";
export type {
  ErrorToastData,
  MainLayoutProps,
  UndoToastData,
} from "./layout/MainLayout";

export { JobAccordion } from "./jobs/JobAccordion";
export type { JobAccordionProps } from "./jobs/JobAccordion";

export { JobCard } from "./jobs/JobCard";
export type { JobCardProps } from "./jobs/JobCard";

export { JobFeed } from "./jobs/JobFeed";
export type { JobFeedProps } from "./jobs/JobFeed";

export { ProfileSettingsTab } from "./settings/ProfileSettingsTab";
export type { ProfileSettingsTabProps } from "./settings/ProfileSettingsTab";

export { SettingsDrawer } from "./settings/SettingsDrawer";
export type { SettingsDrawerProps } from "./settings/SettingsDrawer";

export { SystemSettingsTab } from "./settings/SystemSettingsTab";
export type { SystemSettingsTabProps } from "./settings/SystemSettingsTab";
