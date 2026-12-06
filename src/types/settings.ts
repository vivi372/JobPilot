/**
 * 인앱 웹뷰 세션 유지 및 소셜 자동 재인증에 연동된 소셜 계정 제공자 타입.
 */
export type LinkedSocialProvider = "NONE" | "KAKAO" | "NAVER";

/**
 * `app://session-linked` Tauri 네이티브 이벤트 페이로드 인터페이스.
 */
export interface SessionLinkedPayload {
  /** 연동이 완료된 소셜 계정 제공자 */
  provider: LinkedSocialProvider;
}

/**
 * 메인 창 내부 임베디드 자식 웹뷰의 논리 좌표 및 크기 인터페이스.
 */
export interface WebviewBounds {
  /** 메인 창 좌상단 기준 논리 X 좌표(px) */
  x: number;
  /** 메인 창 좌상단 기준 논리 Y 좌표(px) */
  y: number;
  /** 웹뷰 너비(px) */
  width: number;
  /** 웹뷰 높이(px) */
  height: number;
}

/**
 * `open_social_auth_webview` IPC 커맨드 호출 파라미터 인터페이스.
 */
export interface OpenSocialAuthWebviewParams {
  /** 로그인 팝업을 열 소셜 제공자 (`"KAKAO"` | `"NAVER"`) */
  provider: Exclude<LinkedSocialProvider, "NONE">;
  /** 메인 창 중앙 모달 오버레이 내 임베디드 좌표/크기 */
  bounds: WebviewBounds;
}

/**
 * `update_webview_bounds` IPC 커맨드 호출 파라미터 인터페이스.
 */
export interface UpdateWebviewBoundsParams {
  /** 대상 자식 웹뷰 레이블 (`"job-webview"` | `"social-auth-webview"`) */
  label: string;
  /** 동기화할 최신 논리 좌표/크기 */
  bounds: WebviewBounds;
}

/**
 * `close_webview` IPC 커맨드 호출 파라미터 인터페이스.
 */
export interface CloseWebviewParams {
  /** 닫을 자식 웹뷰 레이블 */
  label: string;
}

/**
 * 앱 전역 설정(`app_settings`) 단일 행 엔티티 인터페이스.
 */
export interface AppSettings {
  /** 단일 행 보장을 위한 고정 기본 키 (선택 사항, 항상 `1`) */
  id?: number;
  /** Gemini LLM 연동용 사용자 API 키 (미설정 시 null) */
  gemini_api_key: string | null;
  /** 1차 하드 룰 필터에서 자동 제외할 블랙리스트 키워드 목록 */
  blacklist_keywords: string[];
  /** 전역 보유 기술 스택 및 활용 툴 풀 */
  global_skills?: string[];
  /** 공고 필터링 및 선호도 평가에 사용할 선호 근무 지역 목록 */
  preferred_locations: string[];
  /** 인앱 웹뷰 세션 유지용 연동 소셜 계정 (`"NONE"` | `"KAKAO"` | `"NAVER"`) */
  linked_social_provider?: LinkedSocialProvider;
  /** 설정 마지막 수정 시각 문자열 */
  updated_at?: string | null;
}

/**
 * `save_settings` IPC 커맨드 호출 시 전달하는 설정 저장 요청 파라미터 인터페이스.
 */
export interface SaveSettingsParams {
  /** 저장할 앱 전역 설정 객체 */
  settings: AppSettings;
}

/**
 * `recommend_blacklist_keywords` IPC 커맨드 호출 시 전달하는 LLM 기피 키워드 추천 파라미터 인터페이스.
 */
export interface RecommendBlacklistParams {
  /** 등록된 사용자 직무 프로필 이름 목록 */
  profile_names: string[];
}

/**
 * 전역 설정 관리 Zustand 스토어(`useSettingsStore`)의 상태 필드 인터페이스.
 */
export interface SettingsStoreState {
  /** 현재 로드된 앱 전역 설정 객체 (초기 로드 전에는 null) */
  settings: AppSettings | null;
  /** Gemini LLM이 추천한 기피 키워드 후보 목록 */
  recommendedBlacklist: string[];
  /** AI 기피 키워드 추천 IPC 요청 진행 중 여부 */
  isRecommendingBlacklist: boolean;
  /** 전역 설정 저장 IPC 요청 진행 중 여부 */
  isSaving: boolean;
  /** 전역 설정 조회 IPC 요청 진행 중 여부 */
  isLoading: boolean;
  /** 최근 전역 설정 IPC 통신 중 발생한 오류 메시지 (정상 시 null) */
  error: string | null;
}

/**
 * 전역 설정 관리 Zustand 스토어(`useSettingsStore`)의 액션 메서드 인터페이스.
 */
export interface SettingsStoreActions {
  /** 백엔드에서 전역 설정을 조회하여 상태를 갱신한다. */
  fetchSettings: () => Promise<void>;
  /** 수정된 전역 설정을 백엔드에 저장하고 상태를 갱신한다. */
  saveSettings: (newSettings: AppSettings) => Promise<void>;
  /** 직무 프로필 이름 목록을 기반으로 LLM 기피 키워드를 추천받는다. */
  recommendBlacklist: (profileNames: string[]) => Promise<string[]>;
}

/**
 * 전역 설정 관리 Zustand 스토어의 전체 상태 및 액션 결합 타입.
 */
export type SettingsStore = SettingsStoreState & SettingsStoreActions;

/**
 * `useAppSettings` 커스텀 훅이 컴포넌트에 노출하는 반환 객체 인터페이스.
 */
export interface UseAppSettingsResult {
  /** 현재 로드된 앱 전역 설정 객체 */
  settings: AppSettings | null;
  /** Gemini LLM이 추천한 기피 키워드 후보 목록 */
  recommendedBlacklist: string[];
  /** AI 기피 키워드 추천 진행 중 여부 */
  isRecommendingBlacklist: boolean;
  /** 설정 저장 진행 중 여부 */
  isSaving: boolean;
  /** 설정 조회 진행 중 여부 */
  isLoading: boolean;
  /** 최근 설정 관련 IPC 오류 메시지 */
  error: string | null;
  /** 전역 설정을 다시 조회하는 함수 */
  fetchSettings: () => Promise<void>;
  /** 전역 설정을 저장하는 함수 */
  saveSettings: (newSettings: AppSettings) => Promise<void>;
  /** 직무 프로필 이름 목록으로 LLM 기피 키워드를 추천받는 함수 */
  recommendBlacklist: (profileNames: string[]) => Promise<string[]>;
}
