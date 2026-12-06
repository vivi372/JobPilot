import { create } from "zustand";
import { extractErrorMessage, loggedInvoke } from "../services/tauri-client";
import type {
  GenerateKeywordsCommandArgs,
  JobProfile,
  ProfileStore,
  QueryExpansionResponse,
  SaveProfileInput,
  SaveProfileResult,
} from "../types";

/**
 * 직무 프로필 목록, 현재 활성 직무 탭 ID 및 Gemini AI 추천 검색어를 관리하는 Zustand 전역 스토어.
 *
 * - 목적: 직무 프로필 CRUD, 상단 직무 탭 전환, LLM 기반 다중 검색어 추천 상태를 중앙에서 관리한다.
 * - 통신 규칙: 모든 백엔드 IPC 호출은 `loggedInvoke` 인터셉터를 경유한다.
 */
export const useProfileStore = create<ProfileStore>()((set) => ({
  profiles: [],
  activeProfileId: null,
  recommendedKeywords: [],
  lastExpansion: null,
  isGeneratingKeywords: false,
  isLoading: false,
  error: null,

  /**
   * 백엔드에서 저장된 전체 직무 프로필 목록을 조회하여 스토어 상태를 갱신한다.
   *
   * - 동작: `activeProfileId`가 아직 `null`인 경우 활성(`is_active`) 프로필 또는 첫 번째 프로필의 `id`를 자동 선택한다.
   * - 에러: 실패 시 `extractErrorMessage`로 정규화한 메시지를 `error`에 기록하고 `isLoading`을 해제한다.
   */
  fetchProfiles: async (): Promise<void> => {
    set({ isLoading: true, error: null });

    try {
      const profiles = await loggedInvoke<JobProfile[]>("get_profiles");
      set((state) => {
        const nextActiveProfileId =
          state.activeProfileId !== null
            ? state.activeProfileId
            : (profiles.find((profile) => profile.is_active)?.id ??
              profiles[0]?.id ??
              null);

        return {
          profiles,
          activeProfileId: nextActiveProfileId,
          isLoading: false,
        };
      });
    } catch (err: unknown) {
      set({
        error: extractErrorMessage(err, "프로필 목록 조회에 실패했습니다."),
        isLoading: false,
      });
    }
  },

  /**
   * 직무 프로필을 신규 생성하거나 기존 프로필을 수정한 뒤 로컬 목록을 불변 업서트한다.
   *
   * - 동작: 반환된 `JobProfile`의 `id`가 기존 `profiles`에 존재하면 교체하고, 없으면 목록 끝에 추가한다. `activeProfileId`가 `null`이면 저장된 프로필 ID를 활성화한다.
   * - 반환값: 백엔드 DB에 저장 완료된 `JobProfile` 객체
   * - 에러: 실패 시 `error` 상태에 메시지를 기록하고 `isLoading`을 해제한 뒤 예외를 재전파한다.
   */
  saveProfile: async (input: SaveProfileInput): Promise<JobProfile> => {
    set({ isLoading: true, error: null });

    try {
      const rawResponse = await loggedInvoke<
        SaveProfileResult | JobProfile,
        SaveProfileInput
      >("save_profile", input);

      const isWrapped =
        rawResponse !== null &&
        typeof rawResponse === "object" &&
        "profile" in rawResponse &&
        "expansion" in rawResponse;
      const savedProfile: JobProfile = isWrapped
        ? (rawResponse as SaveProfileResult).profile
        : (rawResponse as JobProfile);
      const expansion: QueryExpansionResponse | null = isWrapped
        ? (rawResponse as SaveProfileResult).expansion
        : null;

      set((state) => {
        const exists = state.profiles.some(
          (profile) => profile.id === savedProfile.id,
        );
        const nextProfiles = exists
          ? state.profiles.map((profile) =>
              profile.id === savedProfile.id ? savedProfile : profile,
            )
          : [...state.profiles, savedProfile];

        return {
          profiles: nextProfiles,
          activeProfileId: state.activeProfileId ?? savedProfile.id,
          lastExpansion: expansion ?? state.lastExpansion ?? null,
          isLoading: false,
        };
      });

      return savedProfile;
    } catch (err: unknown) {
      set({
        error: extractErrorMessage(err, "직무 프로필 저장에 실패했습니다."),
        isLoading: false,
      });
      throw err;
    }
  },

  /**
   * 지정한 `profileId`의 직무 프로필을 삭제하고 로컬 목록 및 활성 프로필 ID를 갱신한다.
   */
  deleteProfile: async (profileId: number): Promise<void> => {
    set({ isLoading: true, error: null });

    try {
      await loggedInvoke<void, { profile_id: number }>("delete_profile", {
        profile_id: profileId,
      });

      set((state) => {
        const nextProfiles = state.profiles.filter(
          (profile) => profile.id !== profileId,
        );
        const nextActiveProfileId =
          state.activeProfileId === profileId
            ? (nextProfiles[0]?.id ?? null)
            : state.activeProfileId;

        return {
          profiles: nextProfiles,
          activeProfileId: nextActiveProfileId,
          isLoading: false,
        };
      });
    } catch (err: unknown) {
      set({
        error: extractErrorMessage(err, "직무 프로필 삭제에 실패했습니다."),
        isLoading: false,
      });
      throw err;
    }
  },

  /**
   * 직무명과 보유 기술 스택 태그를 기반으로 Gemini LLM 다중 검색 키워드 배열을 생성한다.
   *
   * - 동작: Tauri v2 커맨드 시그니처에 맞춰 `{ request: { profile_name, tech_tags } }` 형태로 전달하고, 반환된 키워드를 `recommendedKeywords`에 반영한다.
   * - 반환값: AI가 추천한 검색 키워드 문자열 배열
   * - 에러: 실패 시 `error` 상태에 메시지를 기록하고 `isGeneratingKeywords`를 해제한 뒤 예외를 재전파한다.
   */
  generateKeywords: async (
    profileName: string,
    techTags: string[],
  ): Promise<string[]> => {
    set({ isGeneratingKeywords: true, error: null });

    try {
      const keywords = await loggedInvoke<
        string[],
        GenerateKeywordsCommandArgs
      >("generate_search_keywords", {
        request: {
          profile_name: profileName,
          tech_tags: techTags,
        },
      });

      set({
        recommendedKeywords: keywords,
        isGeneratingKeywords: false,
      });

      return keywords;
    } catch (err: unknown) {
      set({
        error: extractErrorMessage(
          err,
          "AI 검색 키워드 추천 생성에 실패했습니다.",
        ),
        isGeneratingKeywords: false,
      });
      throw err;
    }
  },

  /**
   * 현재 선택된 상단 직무 탭의 활성 프로필 ID를 변경한다.
   */
  setActiveProfileId: (id: number | null): void => {
    set({ activeProfileId: id });
  },
}));
