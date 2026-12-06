/**
 * 프론트엔드 전역에서 참조하는 공통 타입 배럴 재내보내기 모듈.
 * - 런타임 코드를 포함하지 않으며 순수 타입 선언만 노출한다.
 */
export type { AppDomain, AppErrorResponse, UxTag } from "./error";
export type {
  HealthStatus,
  IpcCallLog,
  IpcErrorLog,
  LoggedInvokeOptions,
  TauriEventHandler,
  TraceContext,
  TraceId,
} from "./trace";
export type {
  CrawlAndRankSummary,
  CrawlJobsParams,
  GetJobPostingsParams,
  JobAppliedPayload,
  JobPlatform,
  JobPostingCard,
  JobSortOrder,
  JobStatusChangedPayload,
  JobStatusType,
  JobStatusValue,
  JobStore,
  JobStoreActions,
  JobStoreState,
  OpenJobForApplyParams,
  OpenJobWebviewParams,
  PlatformType,
  UpdatableJobStatus,
  UpdateJobStatusParams,
  UseJobPostingsResult,
} from "./job";
export type {
  CareerFilter,
  GenerateKeywordsCommandArgs,
  GenerateKeywordsParams,
  JobProfile,
  ProfileStore,
  ProfileStoreActions,
  ProfileStoreState,
  QueryExpansionResponse,
  SaveProfileInput,
  SaveProfileResult,
  UseJobProfilesResult,
} from "./profile";
export type {
  AppSettings,
  CloseWebviewParams,
  LinkedSocialProvider,
  OpenSocialAuthWebviewParams,
  RecommendBlacklistParams,
  SaveSettingsParams,
  SessionLinkedPayload,
  SettingsStore,
  SettingsStoreActions,
  SettingsStoreState,
  UpdateWebviewBoundsParams,
  UseAppSettingsResult,
  WebviewBounds,
} from "./settings";
