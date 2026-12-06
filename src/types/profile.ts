/**
 * 직무 프로필별 통합 경력 조건 필터 인터페이스.
 */
export interface CareerFilter {
  /** 최소 경력 연차 (0: 신입, 1~20: 연차) */
  career_min: number;
  /** 최대 경력 연차 (1~20, null은 '제한 없음') */
  career_max: number | null;
  /** 신입 포함 여부 (기본값: true) */
  include_newbie: boolean;
  /** 경력무관 포함 여부 (기본값: true) */
  include_irrelevant: boolean;
}

/**
 * 신규/기본 프로필에 적용할 기본 경력 조건 필터.
 */
export const DEFAULT_CAREER_FILTER: CareerFilter = {
  career_min: 0,
  career_max: null,
  include_newbie: true,
  include_irrelevant: true,
};

/**
 * 사용자 직무 프로필(`job_profiles`) 엔티티 인터페이스.
 */
export interface JobProfile {
  /** SQLite `job_profiles` 테이블의 고유 기본 키 */
  id: number;
  /** 상단 탭 등에 표시할 직무 프로필 이름 */
  profile_name: string;
  /** 지원 시 참고 또는 입력할 포트폴리오/GitHub URL */
  portfolio_url: string;
  /** 해당 직무에서 보유한 핵심 기술 스택 태그 목록 */
  tech_tags: string[];
  /** 채용 사이트 크롤링에 사용할 다중 검색 키워드 목록 */
  search_keywords: string[];
  /** 해당 직무 프로필에 적용할 기피 키워드 블랙리스트 */
  blacklist_keywords?: string[];
  /** 사람인 자동 지원 시 선택할 이력서 제목 (미설정 시 null) */
  saramin_resume_title: string | null;
  /** 잡코리아 자동 지원 시 선택할 이력서 제목 (미설정 시 null) */
  jobkorea_resume_title: string | null;
  /** 인크루트 자동 지원 시 선택할 이력서 제목 (미설정 시 null) */
  incruit_resume_title: string | null;
  /** 프로필별 통합 경력 조건 필터 (선택 사항, 미지정 시 기본값 사용) */
  career_filter?: CareerFilter;
  /** 기술스택/툴 입력 UI 노출 필요 여부 (LLM/휴리스틱 판별) */
  requires_tech_stack?: boolean;
  /** 프로필 활성화 여부 */
  is_active: boolean;
  /** DB 레코드 최초 생성 시각 문자열 */
  created_at?: string | null;
  /** DB 레코드 마지막 수정 시각 문자열 */
  updated_at?: string | null;
}

/**
 * `save_profile` IPC 커맨드로 프로필 신규 생성 또는 수정을 요청할 때 전달하는 페이로드 인터페이스.
 */
export interface SaveProfileInput {
  /** 수정 대상 프로필 ID (신규 생성 시 null) */
  id: number | null;
  /** 직무 프로필 이름 */
  profile_name: string;
  /** 포트폴리오 또는 GitHub URL */
  portfolio_url: string;
  /** 핵심 기술 스택 태그 목록 */
  tech_tags: string[];
  /** 크롤링 검색 키워드 목록 */
  search_keywords: string[];
  /** 프로필별 기피 키워드 블랙리스트 (선택 사항) */
  blacklist_keywords?: string[];
  /** 사람인 매칭 이력서 제목 (미설정 시 null) */
  saramin_resume_title: string | null;
  /** 잡코리아 매칭 이력서 제목 (미설정 시 null) */
  jobkorea_resume_title: string | null;
  /** 인크루트 매칭 이력서 제목 (미설정 시 null) */
  incruit_resume_title: string | null;
  /** 프로필별 통합 경력 조건 필터 (선택 사항) */
  career_filter?: CareerFilter;
  /** 기술스택/툴 입력 필요 여부 (선택 사항) */
  requires_tech_stack?: boolean;
  /** 프로필 활성화 여부 (선택 사항) */
  is_active?: boolean;
}

/**
 * Gemini LLM 기반 다중 검색어 추천 요청의 내부 파라미터 인터페이스.
 */
export interface GenerateKeywordsParams {
  /** 검색어를 추론할 기준 직무명 */
  profile_name: string;
  /** 검색어 증강에 반영할 핵심 기술 태그 목록 */
  tech_tags: string[];
}

/**
 * Tauri v2 `generate_search_keywords` 커맨드의 `request` 래퍼 인자 인터페이스.
 */
export interface GenerateKeywordsCommandArgs {
  /** 백엔드 컨트롤러가 수신하는 `GenerateKeywordsRequest` 본문 객체 */
  request: GenerateKeywordsParams;
}

/**
 * Gemini 직무 분석 및 확장 응답 DTO (`QueryExpansionResponse`).
 */
export interface QueryExpansionResponse {
  /** 분석 대상 직무명 */
  job_title: string;
  /** 추천 검색 쿼리 목록 */
  queries: string[];
  /** 기술 스택/툴 필터링 필요 여부 */
  requires_tech_stack: boolean;
  /** 직무별 맞춤 기피어 추천 목록 */
  recommended_blacklists: string[];
  /** 판별 사유 */
  reason: string;
}

/**
 * `save_profile` IPC 커맨드가 반환하는 프로필 저장 + 직무 분석 결과 DTO.
 */
export interface SaveProfileResult {
  /** 저장된 최신 직무 프로필 */
  profile: JobProfile;
  /** Gemini(또는 폴백) 직무 분석 결과 */
  expansion: QueryExpansionResponse;
}

/**
 * 직무 프로필 관리 Zustand 스토어(`useProfileStore`)의 상태 필드 인터페이스.
 */
export interface ProfileStoreState {
  /** 저장된 전체 직무 프로필 목록 */
  profiles: JobProfile[];
  /** 현재 선택된 상단 직무 탭 프로필 ID (없으면 null) */
  activeProfileId: number | null;
  /** Gemini LLM이 추천한 임시 다중 검색 키워드 목록 */
  recommendedKeywords: string[];
  /** 최근 프로필 저장 시 반환된 직무 분석/기피어 추천 결과 */
  lastExpansion?: QueryExpansionResponse | null;
  /** AI 다중 검색어 추천 API 호출 진행 중 여부 */
  isGeneratingKeywords: boolean;
  /** 프로필 목록 조회 또는 저장 진행 중 여부 */
  isLoading: boolean;
  /** 최근 프로필/LLM IPC 통신 중 발생한 오류 메시지 (정상 시 null) */
  error: string | null;
}

/**
 * 직무 프로필 관리 Zustand 스토어(`useProfileStore`)의 액션 메서드 인터페이스.
 */
export interface ProfileStoreActions {
  /** 백엔드에서 전체 직무 프로필 목록을 조회하여 상태를 갱신한다. */
  fetchProfiles: () => Promise<void>;
  /** 직무 프로필을 신규 생성하거나 수정하고 로컬 목록을 즉시 반영한다. */
  saveProfile: (input: SaveProfileInput) => Promise<JobProfile>;
  /** 지정한 직무 프로필을 삭제하고 로컬 목록에서 제거한다. */
  deleteProfile: (profileId: number) => Promise<void>;
  /** 직무명과 기술 태그를 기반으로 Gemini LLM 다중 검색어를 생성한다. */
  generateKeywords: (
    profileName: string,
    techTags: string[],
  ) => Promise<string[]>;
  /** 현재 활성화된 상단 직무 탭 프로필 ID를 변경한다. */
  setActiveProfileId: (id: number | null) => void;
}

/**
 * 직무 프로필 관리 Zustand 스토어의 전체 상태 및 액션 결합 타입.
 */
export type ProfileStore = ProfileStoreState & ProfileStoreActions;

/**
 * `useJobProfiles` 커스텀 훅이 컴포넌트에 노출하는 반환 객체 인터페이스.
 */
export interface UseJobProfilesResult {
  /** 저장된 전체 직무 프로필 목록 */
  profiles: JobProfile[];
  /** `activeProfileId`와 일치하는 현재 활성 직무 프로필 객체 (없으면 null) */
  activeProfile: JobProfile | null;
  /** 현재 선택된 활성 직무 프로필 ID */
  activeProfileId: number | null;
  /** AI가 추천한 검색 키워드 배열 */
  recommendedKeywords: string[];
  /** AI 검색 키워드 추천 요청 진행 중 여부 */
  isGeneratingKeywords: boolean;
  /** 프로필 조회 또는 저장 진행 중 여부 */
  isLoading: boolean;
  /** 최근 프로필 관련 IPC 오류 메시지 */
  error: string | null;
  /** 직무 프로필 목록을 다시 조회하는 함수 */
  fetchProfiles: () => Promise<void>;
  /** 직무 프로필을 저장(생성/수정)하는 함수 */
  saveProfile: (input: SaveProfileInput) => Promise<JobProfile>;
  /** 직무 프로필을 삭제하는 함수 */
  deleteProfile: (profileId: number) => Promise<void>;
  /** 직무명과 기술 태그로 AI 검색 키워드를 추천받는 함수 */
  generateKeywords: (
    profileName: string,
    techTags: string[],
  ) => Promise<string[]>;
  /** 활성 직무 탭 프로필 ID를 전환하는 함수 */
  setActiveProfileId: (id: number | null) => void;
}
